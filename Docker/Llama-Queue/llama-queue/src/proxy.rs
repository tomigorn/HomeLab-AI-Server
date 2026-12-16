//! The HTTP side: queue POSTs that name a model, pass everything else straight to llama, stream answers back unchanged.

use crate::class::{self, Ids, Rules};
use crate::ini::Models;
use crate::sched::{Config, Id, Sched};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited, combinators::BoxBody};
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{HeaderMap, Method, Request, Response, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

type Body = BoxBody<Bytes, Box<dyn std::error::Error + Send + Sync>>;

pub struct Settings {
    /// llama router base URL, e.g. http://172.30.11.10:8080
    pub upstream: String,
    pub keys: Vec<String>,
    pub models: Models,
    pub rules: Rules,
    /// Only these peers may read /queue/status and /queue/mine (ai-status).
    pub status_peers: Vec<IpAddr>,
    pub cfg: Config,
    pub max_body: usize,
    pub current: Option<String>,
}

struct Inner {
    sched: Sched,
    waiters: HashMap<Id, oneshot::Sender<()>>,
}

pub struct App {
    s: Settings,
    inner: Mutex<Inner>,
    client: Client<HttpConnector, Body>,
    hasher: RandomState,
    t0: Instant,
}

impl App {
    pub fn new(s: Settings) -> Arc<App> {
        let sched = Sched::new(s.cfg.clone(), s.models.slots().clone(), s.current.clone());
        let mut conn = HttpConnector::new();
        conn.set_nodelay(true);
        let client = Client::builder(TokioExecutor::new()).pool_idle_timeout(Duration::from_secs(30)).build(conn);
        Arc::new(App { s, inner: Mutex::new(Inner { sched, waiters: HashMap::new() }), client, hasher: RandomState::new(), t0: Instant::now() })
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    /// Identities live only as a hash keyed per process start.
    fn hash(&self, key: &str) -> u64 {
        self.hasher.hash_one(key)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn pump(&self) {
        let now = self.now();
        let mut g = self.lock();
        for id in g.sched.admit(now) {
            if let Some(tx) = g.waiters.remove(&id) {
                let _ = tx.send(());
            }
        }
    }

    fn done(&self, id: Id) {
        let now = self.now();
        {
            let mut g = self.lock();
            if g.waiters.remove(&id).is_some() {
                g.sched.cancel(id);
            } else {
                g.sched.finish(id, now);
            }
        }
        self.pump();
    }
}

/// Leaves the queue (waiting) or frees the slot (running) when dropped: client gone, answer done or error.
struct Ticket {
    app: Arc<App>,
    id: Id,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.app.done(self.id);
    }
}

fn full(code: StatusCode, kind: &'static str, body: impl Into<Bytes>) -> Response<Body> {
    let mut r = Response::new(Full::new(body.into()).map_err(|e| match e {}).boxed());
    *r.status_mut() = code;
    r.headers_mut().insert("content-type", HeaderValue::from_static(kind));
    r.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
    r
}

fn error(code: StatusCode, msg: &str) -> Response<Body> {
    let body = json!({"error": {"code": code.as_u16(), "message": msg, "type": "llama_queue"}});
    full(code, "application/json", body.to_string())
}

fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

fn authorized(keys: &[String], h: &HeaderMap) -> bool {
    header(h, "authorization").and_then(|a| a.strip_prefix("Bearer ")).is_some_and(|k| keys.iter().any(|x| x == k.trim()))
}

fn upstream_request(app: &App, parts: &hyper::http::request::Parts, body: Body) -> Option<Request<Body>> {
    let pq = parts.uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let mut b = Request::builder().method(parts.method.clone()).uri(format!("{}{pq}", app.s.upstream));
    for (k, v) in parts.headers.iter() {
        if !class::dropped_header(k.as_str()) {
            b = b.header(k, v);
        }
    }
    b.body(body).ok()
}

async fn forward(app: &Arc<App>, req: Request<Body>, ticket: Option<Ticket>) -> Response<Body> {
    match app.client.request(req).await {
        Ok(res) => {
            let (mut parts, body) = res.into_parts();
            for h in ["connection", "keep-alive", "transfer-encoding", "upgrade", "proxy-connection", "trailer"] {
                parts.headers.remove(h);
            }
            let body = match ticket {
                Some(t) => body
                    .map_frame(move |f| {
                        let _held = &t;
                        f
                    })
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
                    .boxed(),
                None => body.map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>).boxed(),
            };
            Response::from_parts(parts, body)
        }
        Err(e) => {
            eprintln!("upstream error: {e}");
            error(StatusCode::BAD_GATEWAY, "llama-queue: the model server is not answering")
        }
    }
}

#[derive(serde::Serialize)]
struct StatusOut<'a> {
    running: u32,
    waiting: u32,
    model: Option<&'a str>,
}

#[derive(serde::Serialize)]
struct MineOut {
    position: u32,
    running: u32,
    wait_s: u64,
}

fn queue_info(app: &App, peer: IpAddr, req: &Request<Incoming>) -> Response<Body> {
    let path = req.uri().path();
    if path == "/queue/healthz" {
        return full(StatusCode::OK, "text/plain", "ok\n");
    }
    if !app.s.status_peers.contains(&peer) || req.method() != Method::GET {
        return error(StatusCode::FORBIDDEN, "llama-queue: not allowed");
    }
    let now = app.now();
    let g = app.lock();
    match path {
        "/queue/status" => {
            let c = g.sched.counts();
            let out = StatusOut { running: c.running, waiting: c.waiting, model: g.sched.current() };
            full(StatusCode::OK, "application/json", serde_json::to_vec(&out).unwrap_or_default())
        }
        "/queue/mine" => {
            let Some(email) = header(req.headers(), "x-queue-viewer").filter(|e| !e.trim().is_empty()) else {
                return full(StatusCode::OK, "application/json", r#"{"position":0,"running":0,"wait_s":0}"#);
            };
            let m = g.sched.mine(app.hash(&class::viewer_key(email)), now);
            let out = MineOut { position: m.position, running: m.running, wait_s: m.wait_s };
            full(StatusCode::OK, "application/json", serde_json::to_vec(&out).unwrap_or_default())
        }
        _ => error(StatusCode::NOT_FOUND, "llama-queue: unknown path"),
    }
}

pub async fn handle(app: Arc<App>, peer: IpAddr, req: Request<Incoming>) -> Response<Body> {
    if req.uri().path().starts_with("/queue/") {
        return queue_info(&app, peer, &req);
    }
    if req.method() != Method::POST {
        let (parts, body) = req.into_parts();
        let body = body.map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>).boxed();
        return match upstream_request(&app, &parts, body) {
            Some(r) => forward(&app, r, None).await,
            None => error(StatusCode::BAD_REQUEST, "llama-queue: bad request"),
        };
    }
    let (parts, body) = req.into_parts();
    let bytes = match Limited::new(body, app.s.max_body).collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => return error(StatusCode::PAYLOAD_TOO_LARGE, "llama-queue: request body too large or broken"),
    };
    let model = serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v.get("model").and_then(Value::as_str).map(str::to_string));
    let instance = model.as_deref().and_then(|m| app.s.models.instance(m)).map(str::to_string);
    let fwd_body = || Full::new(bytes.clone()).map_err(|e| match e {}).boxed();
    let Some(instance) = instance else {
        return match upstream_request(&app, &parts, fwd_body()) {
            Some(r) => forward(&app, r, None).await,
            None => error(StatusCode::BAD_REQUEST, "llama-queue: bad request"),
        };
    };
    if !authorized(&app.s.keys, &parts.headers) {
        return error(StatusCode::UNAUTHORIZED, "Invalid API Key");
    }
    let h = &parts.headers;
    let class = class::class_of(&app.s.rules, peer, &instance, header(h, "x-queue-class"));
    let ids = Ids { email: header(h, "x-openwebui-user-email"), queue_user: header(h, "x-queue-user"), forwarded_for: header(h, "x-forwarded-for") };
    let user = app.hash(&class::user_key(&app.s.rules, peer, &ids));
    let (tx, rx) = oneshot::channel();
    let id = {
        let now = app.now();
        let mut g = app.lock();
        let id = g.sched.enqueue(&instance, user, class, now);
        g.waiters.insert(id, tx);
        id
    };
    let ticket = Ticket { app: app.clone(), id };
    app.pump();
    if rx.await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "llama-queue: dropped from the queue");
    }
    let Some(up) = upstream_request(&app, &parts, fwd_body()) else {
        return error(StatusCode::BAD_REQUEST, "llama-queue: bad request");
    };
    forward(&app, up, Some(ticket)).await
}

/// Accept loop plus a 1 s tick, so the max wait forces a switch even when nothing else happens.
pub async fn serve(app: Arc<App>, listener: TcpListener) {
    let ticker = app.clone();
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(1));
        loop {
            iv.tick().await;
            ticker.pump();
        }
    });
    loop {
        let Ok((stream, addr)) = listener.accept().await else { continue };
        let _ = stream.set_nodelay(true);
        let app = app.clone();
        tokio::spawn(async move {
            let peer = canonical(addr);
            let svc = service_fn(move |req| {
                let app = app.clone();
                async move { Ok::<_, std::convert::Infallible>(handle(app, peer, req).await) }
            });
            let _ = http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(Duration::from_secs(30))
                .serve_connection(TokioIo::new(stream), svc)
                .await;
        });
    }
}

fn canonical(a: SocketAddr) -> IpAddr {
    match a.ip() {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        ip => ip,
    }
}
