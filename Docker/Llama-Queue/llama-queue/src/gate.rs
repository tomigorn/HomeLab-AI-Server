//! Image gate in front of ComfyUI (spec docs/specs/image-generation.md, items 3 and 5): every job passes the hard block, then waits for the GPU like a model switch (running answers finish), llama unloads, ComfyUI runs, ComfyUI frees the card, the next chat loads llama again.

use crate::class::{self, Ids};
use crate::imageblock::{self, Block};
use crate::proxy::{self, App, Body, Ticket, error, full, header};
use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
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
/// ComfyUI acts on /free at its next idle tick (about 1 s).
const FREE_SETTLE: Duration = Duration::from_millis(1500);
const REFUSAL_MINOR: &str = "Refused: this image request involves minors in a sexual context. This is blocked and cannot be changed.";
const REFUSAL_PERSON: &str = "Refused: sexual or compromising images of real, identifiable people (named people, or uploaded photos) are blocked. Describe an invented adult instead, without a real name or photo.";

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
    }
}

fn refuse(app: &App, b: Block) {
    let n = app.refused.fetch_add(1, Ordering::Relaxed) + 1;
    eprintln!("image request refused ({}), {n} since start", kind(b));
}

/// Prompt texts of a ComfyUI API workflow (the node with id "negative" excluded) and whether it edits a loaded image.
pub fn texts_of(workflow: &serde_json::Map<String, Value>) -> (Vec<String>, bool) {
    let mut texts = vec![];
    let mut edit = false;
    for (id, node) in workflow {
        let ct = node.get("class_type").and_then(Value::as_str).unwrap_or("");
        if ct.starts_with("LoadImage") {
            edit = true;
        }
        if id == "negative" {
            continue;
        }
        if let Some(inputs) = node.get("inputs").and_then(Value::as_object) {
            for (k, v) in inputs {
                if let (Some(s), true) = (
                    v.as_str(),
                    matches!(
                        k.as_str(),
                        "text" | "prompt" | "text_g" | "text_l" | "instruction"
                    ),
                ) {
                    texts.push(s.to_string());
                }
            }
        }
    }
    (texts, edit)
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
    tokio::time::sleep(FREE_SETTLE).await;
    drop(ticket);
}

async fn prompt(
    app: Arc<App>,
    peer: IpAddr,
    comfy: String,
    req: Request<Incoming>,
) -> Response<Body> {
    let (parts, body) = req.into_parts();
    let Ok(c) = Limited::new(body, app.s.max_body).collect().await else {
        return error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "image gate: request body too large or broken",
        );
    };
    let bytes = c.to_bytes();
    let Some(wf) = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v.get("prompt").and_then(Value::as_object).cloned())
    else {
        return error(StatusCode::BAD_REQUEST, "image gate: no workflow");
    };
    let (texts, edit) = texts_of(&wf);
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    if let Some(b) = imageblock::check(&refs, edit) {
        refuse(&app, b);
        let msg = if b == Block::Minor {
            REFUSAL_MINOR
        } else {
            REFUSAL_PERSON
        };
        let out = json!({"error": {"type": "image_refused", "message": msg}, "block": kind(b)});
        return full(StatusCode::FORBIDDEN, "application/json", out.to_string());
    }
    let h = &parts.headers;
    let class = class::class_of(&app.s.rules, peer, IMAGE, header(h, "x-queue-class"));
    let ids = Ids {
        email: header(h, "x-openwebui-user-email"),
        queue_user: header(h, "x-queue-user"),
        forwarded_for: header(h, "x-forwarded-for"),
    };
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

async fn check(app: &App, req: Request<Incoming>) -> Response<Body> {
    let Ok(c) = Limited::new(req.into_body(), 1 << 20).collect().await else {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "image gate: body too large");
    };
    let v: Value = serde_json::from_slice(&c.to_bytes()).unwrap_or(Value::Null);
    let texts: Vec<&str> = v
        .get("texts")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let edit = v.get("edit").and_then(Value::as_bool).unwrap_or(false);
    let b = imageblock::check(&texts, edit);
    if let Some(b) = b {
        refuse(app, b);
    }
    let out = json!({"block": b.map(kind), "message": b.map(|b| if b == Block::Minor { REFUSAL_MINOR } else { REFUSAL_PERSON })});
    full(StatusCode::OK, "application/json", out.to_string())
}

/// WebSocket (/ws): ComfyUI's progress messages, tunnelled byte for byte.
async fn tunnel(comfy: &str, req: Request<Incoming>) -> Response<Body> {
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
    let pq = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/")
        .to_string();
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
    let path = req.uri().path();
    let p = path
        .strip_prefix("/api")
        .filter(|p| p.starts_with('/'))
        .unwrap_or(path)
        .to_string();
    if req.headers().get("upgrade").is_some() {
        return tunnel(&comfy, req).await;
    }
    match (req.method(), p.as_str()) {
        (&Method::POST, "/image/check") => check(&app, req).await,
        (&Method::POST, "/prompt") => prompt(app, peer, comfy, req).await,
        _ => {
            let (parts, body) = req.into_parts();
            let body = body
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
                .boxed();
            match proxy::request_to(&comfy, &parts, body, true) {
                Some(r) => proxy::forward(&app, r, None).await,
                None => error(StatusCode::BAD_REQUEST, "image gate: bad request"),
            }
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
