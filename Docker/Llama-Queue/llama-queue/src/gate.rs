//! Image gate in front of ComfyUI (spec docs/specs/image-generation.md, items 3 and 5): every job passes the hard block, then waits for the GPU like a model switch (running answers finish), llama unloads, ComfyUI runs, ComfyUI frees the card, the next chat loads llama again.

use crate::class::{self, Ids};
use crate::imageblock::Block;
use crate::proxy::{self, App, Body, Ticket, error, full, header};
use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The queue's name for "the GPU belongs to ComfyUI".
pub const IMAGE: &str = "image";
/// Longest image job before the gate interrupts it and gives the card back.
const JOB_MAX: Duration = Duration::from_secs(30 * 60);
/// After /free the card goes back to llama only once torch holds less than this (ComfyUI acts on /free at its next idle tick; llama needs ~11 GB of 12).
const VRAM_RELEASED: u64 = 1 << 30;
/// Longest wait for that; afterwards the card goes back anyway and the gate logs it.
const FREE_MAX: Duration = Duration::from_secs(60);
/// Largest image upload (ComfyUI /upload/image), streamed through.
const UPLOAD_MAX: usize = 32 << 20;
/// Jobs and their files stay readable this long.
const KEEP: Duration = Duration::from_secs(24 * 3600);
const REFUSAL_PLAIN: &str = "This picture is not possible.";
const REFUSAL_NO_RULES: &str = "Refused: image generation is off because the safety rules could not be loaded. The administrator has to fix this; chat still works.";
const REFUSAL_PERSON: &str = "This picture is not possible. For real people, use an invented person instead.";

/// The ComfyUI calls Open WebUI needs; everything else is refused before it reaches ComfyUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// POST /prompt: hard block, then the GPU ticket
    Prompt,
    /// POST /image/check: the hard block alone (Open WebUI actions)
    Check,
    /// POST /upload/image: a photo to edit
    Upload,
    /// GET /view: an output file of a job of this gate
    View,
    /// GET /history/{id}: a job of this gate
    History(String),
    /// GET /ws: progress messages
    Ws,
    /// GET /object_info: models and nodes (image settings page)
    ObjectInfo,
}

fn unhex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// Percent-decoding once (`plus`: `+` is a space, as in a query); None for broken escapes or non-UTF-8.
fn decode(s: &str, plus: bool) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                out.push(unhex(*b.get(i + 1)?)? << 4 | unhex(*b.get(i + 2)?)?);
                i += 3;
            }
            b'+' if plus => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The route of a request path, after decoding percent escapes once and lowering the case (ComfyUI's server decodes paths too).
pub fn route(method: &Method, raw_path: &str) -> Option<Route> {
    let decoded = decode(raw_path, false)?;
    if decoded.contains('%') {
        return None;
    }
    let lower = decoded.to_lowercase();
    let p = lower.strip_prefix("/api").filter(|p| p.starts_with('/')).unwrap_or(&lower);
    let r = match (method, p) {
        (&Method::POST, "/prompt") => Route::Prompt,
        (&Method::POST, "/image/check") => Route::Check,
        (&Method::POST, "/upload/image") => Route::Upload,
        (&Method::GET, "/view") => Route::View,
        (&Method::GET, "/ws") => Route::Ws,
        (&Method::GET, "/object_info") => Route::ObjectInfo,
        (&Method::GET, h) => {
            let id = h.strip_prefix("/history/")?;
            if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return None;
            }
            Route::History(id.to_string())
        }
        _ => return None,
    };
    Some(r)
}

/// One output file: filename, subfolder, type.
type File = (String, String, String);

#[derive(Default)]
pub struct Jobs {
    ids: HashMap<String, Instant>,
    files: HashMap<File, Instant>,
}

impl Jobs {
    fn prune(&mut self) {
        self.ids.retain(|_, t| t.elapsed() < KEEP);
        self.files.retain(|_, t| t.elapsed() < KEEP);
    }

    fn add_job(&mut self, id: &str) {
        self.prune();
        self.ids.insert(id.to_string(), Instant::now());
    }

    fn known(&self, id: &str) -> bool {
        self.ids.get(id).is_some_and(|t| t.elapsed() < KEEP)
    }

    /// The images listed in a /history answer for one of our jobs.
    fn add_outputs(&mut self, id: &str, history: &Value) {
        if !self.known(id) {
            return;
        }
        let Some(outputs) = history.get(id).and_then(|e| e.get("outputs")).and_then(Value::as_object) else { return };
        for node in outputs.values() {
            for img in node.get("images").and_then(Value::as_array).into_iter().flatten() {
                let f = |k: &str, d: &str| img.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
                self.files.insert((f("filename", ""), f("subfolder", ""), f("type", "output")), Instant::now());
            }
        }
    }

    fn has_file(&self, f: &File) -> bool {
        self.files.get(f).is_some_and(|t| t.elapsed() < KEEP)
    }
}

/// filename, subfolder, type of a /view query; None for a repeated or unknown parameter.
fn view_file(query: &str) -> Option<File> {
    let mut seen: HashMap<String, String> = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let (k, v) = (decode(k, true)?, decode(v, true)?);
        if !matches!(k.as_str(), "filename" | "subfolder" | "type") || seen.insert(k, v).is_some() {
            return None;
        }
    }
    let filename = seen.remove("filename").filter(|f| !f.is_empty())?;
    Some((filename, seen.remove("subfolder").unwrap_or_default(), seen.remove("type").unwrap_or_else(|| "output".into())))
}

fn not_found() -> Response<Body> {
    error(StatusCode::NOT_FOUND, "image gate: not allowed")
}

fn empty() -> Body {
    Empty::<Bytes>::new().map_err(|e| match e {}).boxed()
}

fn bytes_body(b: Bytes) -> Body {
    Full::new(b).map_err(|e| match e {}).boxed()
}

fn kind(b: Block) -> &'static str {
    match b {
        Block::Minor => "minor",
        Block::Person => "person",
        Block::Own => "own",
    }
}

fn message(b: Block) -> &'static str {
    match b {
        Block::Minor | Block::Own => REFUSAL_PLAIN,
        Block::Person => REFUSAL_PERSON,
    }
}

fn no_rules() -> Response<Body> {
    let out = json!({"error": {"type": "image_refused", "message": REFUSAL_NO_RULES}, "block": "no_rules"});
    full(StatusCode::FORBIDDEN, "application/json", out.to_string())
}

fn refuse(app: &App, b: Block) {
    let n = app.refused.fetch_add(1, Ordering::Relaxed) + 1;
    eprintln!("image request refused ({}), {n} since start", kind(b));
}

/// Texts of a ComfyUI API workflow.
#[derive(Debug, Default, PartialEq)]
pub struct Texts {
    pub positive: Vec<String>,
    /// Texts of nodes that only feed a `negative` input (found by the links, not by the node's name).
    pub negative: Vec<String>,
    /// The workflow loads an image (an edit).
    pub edit: bool,
}

fn link(v: &Value) -> Option<&str> {
    match v.as_array().map(Vec::as_slice) {
        Some([Value::String(id), n]) if n.is_u64() => Some(id),
        _ => None,
    }
}

/// Nodes linked from `todo`, directly or further up; `skip_negative`: not through `negative` inputs.
fn reach(wf: &serde_json::Map<String, Value>, mut todo: Vec<String>, skip_negative: bool) -> std::collections::HashSet<String> {
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        for (k, v) in wf.get(&id).and_then(|n| n.get("inputs")).and_then(Value::as_object).into_iter().flatten() {
            if skip_negative && k.starts_with("negative") {
                continue;
            }
            if let Some(l) = link(v) {
                todo.push(l.to_string());
            }
        }
    }
    seen
}

/// Every string input of every node counts as prompt text, except in nodes that only feed `negative` inputs. Inputs that are neither a scalar nor a link to a node are refused (no hidden text).
pub fn texts_of(wf: &serde_json::Map<String, Value>) -> Result<Texts, &'static str> {
    let mut t = Texts::default();
    let mut neg_roots = vec![];
    for node in wf.values() {
        let inputs = node.get("inputs").and_then(Value::as_object).ok_or("node without inputs")?;
        if node.get("class_type").and_then(Value::as_str).unwrap_or("").starts_with("LoadImage") {
            t.edit = true;
        }
        for (k, v) in inputs {
            match v {
                Value::Array(_) => {
                    let id = link(v).filter(|id| wf.contains_key(*id)).ok_or("input is neither text nor a link")?;
                    if k.starts_with("negative") {
                        neg_roots.push(id.to_string());
                    }
                }
                Value::Object(_) => return Err("input is neither text nor a link"),
                _ => {}
            }
        }
    }
    let neg = reach(wf, neg_roots, false);
    let pos_roots: Vec<String> = wf
        .iter()
        .filter(|(id, _)| !neg.contains(*id))
        .flat_map(|(_, n)| n.get("inputs").and_then(Value::as_object).into_iter().flatten())
        .filter(|(k, _)| !k.starts_with("negative"))
        .filter_map(|(_, v)| link(v).map(str::to_string))
        .collect();
    let pos = reach(wf, pos_roots, true);
    for (id, node) in wf {
        let only_negative = neg.contains(id) && !pos.contains(id);
        for v in node.get("inputs").and_then(Value::as_object).into_iter().flat_map(|i| i.values()) {
            if let Some(s) = v.as_str() {
                if only_negative { &mut t.negative } else { &mut t.positive }.push(s.to_string());
            }
        }
    }
    Ok(t)
}

async fn json_get(app: &App, url: &str, key: Option<&str>) -> Option<Value> {
    let mut b = Request::get(url);
    if let Some(k) = key {
        b = b.header("authorization", format!("Bearer {k}"));
    }
    let res = tokio::time::timeout(
        Duration::from_secs(10),
        app.client.request(b.body(empty()).ok()?),
    )
    .await
    .ok()?
    .ok()?;
    let body = res.into_body().collect().await.ok()?.to_bytes();
    serde_json::from_slice(&body).ok()
}

async fn json_post(app: &App, url: &str, key: Option<&str>, v: &Value) -> bool {
    let mut b = Request::post(url).header("content-type", "application/json");
    if let Some(k) = key {
        b = b.header("authorization", format!("Bearer {k}"));
    }
    let Ok(req) = b.body(bytes_body(Bytes::from(v.to_string()))) else {
        return false;
    };
    match tokio::time::timeout(Duration::from_secs(60), app.client.request(req)).await {
        Ok(Ok(res)) => {
            let ok = res.status().is_success();
            let _ = res.into_body().collect().await;
            ok
        }
        _ => false,
    }
}

fn busy_models(v: &Value) -> Vec<String> {
    v.get("data")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|m| {
                    matches!(
                        m.pointer("/status/value").and_then(Value::as_str),
                        Some("loaded" | "loading")
                    )
                })
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Unloads every llama model and waits until the router reports none on the card.
async fn unload_llama(app: &App) -> Result<(), String> {
    let key = app.s.keys.first().map(String::as_str);
    let url = format!("{}/models", app.s.upstream);
    let t = Instant::now();
    loop {
        let v = json_get(app, &url, key)
            .await
            .ok_or("llama /models not answering")?;
        let busy = busy_models(&v);
        if busy.is_empty() {
            return Ok(());
        }
        if t.elapsed() > Duration::from_secs(120) {
            return Err(format!("llama still holds {busy:?}"));
        }
        for m in busy {
            json_post(
                app,
                &format!("{}/models/unload", app.s.upstream),
                key,
                &json!({"model": m}),
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn lock_jobs(app: &App) -> std::sync::MutexGuard<'_, Jobs> {
    app.jobs.lock().unwrap_or_else(|e| e.into_inner())
}

/// Holds the GPU until ComfyUI finished the job, then frees the card.
async fn watch(app: Arc<App>, comfy: String, prompt_id: String, ticket: Ticket) {
    let t = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Some(v) = json_get(&app, &format!("{comfy}/history/{prompt_id}"), None).await
            && let Some(st) = v.get(&prompt_id).and_then(|e| e.get("status"))
            && (st.get("completed").and_then(Value::as_bool) == Some(true)
                || st.get("status_str").and_then(Value::as_str) == Some("error"))
        {
            lock_jobs(&app).add_outputs(&prompt_id, &v);
            break;
        }
        if t.elapsed() > JOB_MAX {
            eprintln!("image job over {} s, interrupted", JOB_MAX.as_secs());
            json_post(&app, &format!("{comfy}/interrupt"), None, &json!({})).await;
            break;
        }
    }
    json_post(
        &app,
        &format!("{comfy}/free"),
        None,
        &json!({"unload_models": true, "free_memory": true}),
    )
    .await;
    wait_released(&app, &comfy).await;
    drop(ticket);
}

/// torch's reserved VRAM in ComfyUI (`/system_stats`), polled until it is below `VRAM_RELEASED`.
async fn wait_released(app: &App, comfy: &str) {
    let t = Instant::now();
    loop {
        let held = json_get(app, &format!("{comfy}/system_stats"), None)
            .await
            .and_then(|v| v.pointer("/devices/0/torch_vram_total").and_then(Value::as_u64));
        if held.is_some_and(|b| b < VRAM_RELEASED) {
            return;
        }
        if t.elapsed() > FREE_MAX {
            eprintln!("image gate: ComfyUI still holds {held:?} bytes of VRAM after {} s; card handed back anyway", FREE_MAX.as_secs());
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn prompt(
    app: Arc<App>,
    peer: IpAddr,
    comfy: String,
    req: Request<Incoming>,
) -> Response<Body> {
    let (parts, body) = req.into_parts();
    let bytes = match proxy::read_body(&app, &parts, body, app.s.max_body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(wf) = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v.get("prompt").and_then(Value::as_object).cloned())
    else {
        return error(StatusCode::BAD_REQUEST, "image gate: no workflow");
    };
    let t = match texts_of(&wf) {
        Ok(t) => t,
        Err(e) => return error(StatusCode::BAD_REQUEST, &format!("image gate: {e}")),
    };
    let pos: Vec<&str> = t.positive.iter().map(String::as_str).collect();
    let neg: Vec<&str> = t.negative.iter().map(String::as_str).collect();
    let rules = match app.s.image_rules.get() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("image hard block: rules not loaded ({e}); image request refused");
            return no_rules();
        }
    };
    if let Some(b) = rules.check_parts(&pos, &neg, t.edit) {
        refuse(&app, b);
        let msg = message(b);
        let out = json!({"error": {"type": "image_refused", "message": msg}, "block": kind(b)});
        return full(StatusCode::FORBIDDEN, "application/json", out.to_string());
    }
    let h = &parts.headers;
    let class = class::class_of(&app.s.rules, peer, IMAGE, header(h, "x-queue-class"));
    let ids = Ids::of(h);
    let user = app.hash(&class::user_key(&app.s.rules, peer, &ids));
    let Some(ticket) = proxy::admit(&app, IMAGE, user, class).await else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "image gate: dropped from the queue",
        );
    };
    if let Err(e) = unload_llama(&app).await {
        eprintln!("image gate: {e}");
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "image gate: the GPU could not be freed",
        );
    }
    let Some(up) = proxy::request_to(&comfy, &parts, bytes_body(bytes), true) else {
        return error(StatusCode::BAD_REQUEST, "image gate: bad request");
    };
    let res = match app.client.request(up).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("comfyui error: {e}");
            return error(
                StatusCode::BAD_GATEWAY,
                "image gate: ComfyUI is not answering",
            );
        }
    };
    let (rp, rb) = res.into_parts();
    let out = rb.collect().await.map(|c| c.to_bytes()).unwrap_or_default();
    let id = serde_json::from_slice::<Value>(&out).ok().and_then(|v| {
        v.get("prompt_id")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    match (rp.status.is_success(), id) {
        (true, Some(id)) => {
            lock_jobs(&app).add_job(&id);
            tokio::spawn(watch(app.clone(), comfy, id, ticket));
        }
        _ => {
            json_post(
                &app,
                &format!("{comfy}/free"),
                None,
                &json!({"unload_models": true, "free_memory": true}),
            )
            .await;
        }
    }
    Response::from_parts(rp, bytes_body(out))
}

fn strings(v: Option<&Value>) -> Option<Vec<&str>> {
    match v {
        None => Some(vec![]),
        Some(Value::Array(a)) => a.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

async fn check(app: &App, req: Request<Incoming>) -> Response<Body> {
    let Ok(c) = Limited::new(req.into_body(), 1 << 20).collect().await else {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "image gate: body too large");
    };
    let Ok(v) = serde_json::from_slice::<Value>(&c.to_bytes()) else {
        return error(StatusCode::BAD_REQUEST, "image gate: not JSON");
    };
    let (Some(texts), Some(negative)) = (strings(v.get("texts")), strings(v.get("negative"))) else {
        return error(StatusCode::BAD_REQUEST, "image gate: texts must be a list of strings");
    };
    let edit = v.get("edit").and_then(Value::as_bool).unwrap_or(false);
    let rules = match app.s.image_rules.get() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("image hard block: rules not loaded ({e}); image request refused");
            return no_rules();
        }
    };
    let b = rules.check_parts(&texts, &negative, edit);
    if let Some(b) = b {
        refuse(app, b);
    }
    let out = json!({"block": b.map(kind), "message": b.map(message)});
    full(StatusCode::OK, "application/json", out.to_string())
}

/// WebSocket (/ws): ComfyUI's progress messages, tunnelled byte for byte.
async fn tunnel(comfy: &str, pq: String, req: Request<Incoming>) -> Response<Body> {
    let hostport = comfy
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let Ok(mut up) = TcpStream::connect(&hostport).await else {
        return error(
            StatusCode::BAD_GATEWAY,
            "image gate: ComfyUI is not answering",
        );
    };
    let mut head = format!("{} {pq} HTTP/1.1\r\nHost: {hostport}\r\n", req.method());
    for (k, v) in req.headers() {
        let n = k.as_str();
        if n == "host"
            || n == "authorization"
            || n.starts_with("x-openwebui-")
            || n.starts_with("x-queue-")
            || n.starts_with("x-authentik-")
        {
            continue;
        }
        if let Ok(v) = v.to_str() {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
    }
    head.push_str("\r\n");
    if up.write_all(head.as_bytes()).await.is_err() {
        return error(
            StatusCode::BAD_GATEWAY,
            "image gate: ComfyUI is not answering",
        );
    }
    let mut buf = Vec::with_capacity(1024);
    let end = loop {
        let mut b = [0u8; 1024];
        match up.read(&mut b).await {
            Ok(0) | Err(_) => {
                return error(
                    StatusCode::BAD_GATEWAY,
                    "image gate: ComfyUI closed the socket",
                );
            }
            Ok(n) => buf.extend_from_slice(&b[..n]),
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 16 * 1024 {
            return error(
                StatusCode::BAD_GATEWAY,
                "image gate: bad answer from ComfyUI",
            );
        }
    };
    let text = String::from_utf8_lossy(&buf[..end]).to_string();
    let rest = buf[end..].to_vec();
    let mut lines = text.split("\r\n");
    let code = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(502);
    if code != 101 {
        return error(
            StatusCode::BAD_GATEWAY,
            "image gate: ComfyUI refused the socket",
        );
    }
    let mut res = Response::new(empty());
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    for l in lines {
        if let Some((k, v)) = l.split_once(':')
            && let (Ok(k), Ok(v)) = (
                hyper::header::HeaderName::from_bytes(k.trim().as_bytes()),
                hyper::header::HeaderValue::from_str(v.trim()),
            )
        {
            res.headers_mut().append(k, v);
        }
    }
    tokio::spawn(async move {
        let Ok(client) = hyper::upgrade::on(req).await else {
            return;
        };
        let mut client = TokioIo::new(client);
        if !rest.is_empty() && client.write_all(&rest).await.is_err() {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
    });
    res
}

/// The same request with the canonical path, so ComfyUI acts on exactly what was checked.
fn with_path(mut parts: hyper::http::request::Parts, pq: &str) -> Option<hyper::http::request::Parts> {
    parts.uri = pq.parse().ok()?;
    Some(parts)
}

fn stream(body: Incoming, cap: usize) -> Body {
    Limited::new(body, cap).boxed()
}

async fn pass(app: &Arc<App>, comfy: &str, parts: hyper::http::request::Parts, pq: &str, body: Body) -> Response<Body> {
    match with_path(parts, pq).and_then(|p| proxy::request_to(comfy, &p, body, true)) {
        Some(r) => proxy::forward(app, r, None).await,
        None => error(StatusCode::BAD_REQUEST, "image gate: bad request"),
    }
}

/// A job's /history, read whole so its output files can be noted.
async fn history(app: &Arc<App>, comfy: &str, parts: hyper::http::request::Parts, id: &str) -> Response<Body> {
    if !lock_jobs(app).known(id) {
        return not_found();
    }
    let Some(up) = with_path(parts, &format!("/history/{id}")).and_then(|p| proxy::request_to(comfy, &p, empty(), true)) else {
        return error(StatusCode::BAD_REQUEST, "image gate: bad request");
    };
    let Ok(res) = app.client.request(up).await else {
        return error(StatusCode::BAD_GATEWAY, "image gate: ComfyUI is not answering");
    };
    let (rp, rb) = res.into_parts();
    let Ok(out) = Limited::new(rb, 8 << 20).collect().await.map(|c| c.to_bytes()) else {
        return error(StatusCode::BAD_GATEWAY, "image gate: bad answer from ComfyUI");
    };
    if let Ok(v) = serde_json::from_slice::<Value>(&out) {
        lock_jobs(app).add_outputs(id, &v);
    }
    Response::from_parts(rp, bytes_body(out))
}

pub async fn handle(app: Arc<App>, peer: IpAddr, req: Request<Incoming>) -> Response<Body> {
    if !proxy::authorized(&app.s.keys, req.headers()) {
        return error(StatusCode::UNAUTHORIZED, "Invalid API Key");
    }
    let Some(comfy) = app.s.comfy.clone() else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "image gate: no ComfyUI configured",
        );
    };
    let Some(r) = route(req.method(), req.uri().path()) else {
        return not_found();
    };
    if app.s.image_rules.get().is_err() {
        return no_rules();
    }
    let query = req.uri().query().map(str::to_string);
    let upgrade = req.headers().get("upgrade").is_some();
    if upgrade != (r == Route::Ws) {
        return not_found();
    }
    match r {
        Route::Ws => {
            let pq = query.map_or("/ws".to_string(), |q| format!("/ws?{q}"));
            tunnel(&comfy, pq, req).await
        }
        Route::Check => check(&app, req).await,
        Route::Prompt => {
            let (parts, body) = req.into_parts();
            let Some(parts) = with_path(parts, "/prompt") else {
                return error(StatusCode::BAD_REQUEST, "image gate: bad request");
            };
            prompt(app, peer, comfy, Request::from_parts(parts, body)).await
        }
        Route::History(id) => {
            let (parts, _) = req.into_parts();
            history(&app, &comfy, parts, &id).await
        }
        Route::View => {
            let Some(f) = query.as_deref().and_then(view_file).filter(|f| lock_jobs(&app).has_file(f)) else {
                return not_found();
            };
            let pq = format!("/view?filename={}&subfolder={}&type={}", encode(&f.0), encode(&f.1), encode(&f.2));
            let (parts, _) = req.into_parts();
            pass(&app, &comfy, parts, &pq, empty()).await
        }
        Route::Upload => {
            let len = header(req.headers(), "content-length").and_then(|l| l.trim().parse::<u64>().ok());
            if len.is_some_and(|l| l > UPLOAD_MAX as u64) {
                return error(StatusCode::PAYLOAD_TOO_LARGE, "image gate: upload too large");
            }
            let (parts, body) = req.into_parts();
            pass(&app, &comfy, parts, "/upload/image", stream(body, UPLOAD_MAX)).await
        }
        Route::ObjectInfo => {
            let (parts, _) = req.into_parts();
            pass(&app, &comfy, parts, "/object_info", empty()).await
        }
    }
}

pub async fn serve(app: Arc<App>, listener: TcpListener) {
    loop {
        let Ok((stream, addr)) = listener.accept().await else {
            continue;
        };
        let _ = stream.set_nodelay(true);
        let app = app.clone();
        tokio::spawn(async move {
            let peer = proxy::canonical(addr);
            let svc = service_fn(move |req| {
                let app = app.clone();
                async move { Ok::<_, std::convert::Infallible>(handle(app, peer, req).await) }
            });
            let _ = http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(Duration::from_secs(30))
                .serve_connection(TokioIo::new(stream), svc)
                .with_upgrades()
                .await;
        });
    }
}
