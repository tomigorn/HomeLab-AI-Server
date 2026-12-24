//! The proxy against a fake llama router: streaming, slots, headers, keys, disconnects.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::{Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use llama_queue::class::Rules;
use llama_queue::ini::Models;
use llama_queue::proxy::{self, App, Settings};
use llama_queue::sched::Config;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const INI: &str = "[*]\nparallel = 1\n[main]\nparallel = 3\nalias = main-nothink\n[unc]\nparallel = 3\n";

#[derive(Default)]
struct Fake {
    in_flight: HashMap<String, u32>,
    max_in_flight: u32,
    both_models_at_once: bool,
    headers: Vec<Vec<String>>,
    starts: Vec<String>,
}

struct Leave(Arc<Mutex<Fake>>, String);
impl Drop for Leave {
    fn drop(&mut self) {
        let mut f = self.0.lock().unwrap();
        *f.in_flight.get_mut(&self.1).unwrap() -= 1;
    }
}

async fn fake_llama(state: Arc<Mutex<Fake>>) -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (s, _) = l.accept().await.unwrap();
            let state = state.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let state = state.clone();
                    async move {
                        type B = http_body_util::combinators::BoxBody<Bytes, std::convert::Infallible>;
                        if req.method() == hyper::Method::GET {
                            state.lock().unwrap().starts.push(format!("GET {}", req.uri()));
                            let body: B = Full::new(Bytes::from_static(br#"{"data":[{"id":"main","status":{"value":"loaded"}}]}"#)).boxed();
                            return Ok::<_, std::convert::Infallible>(Response::new(body));
                        }
                        let names: Vec<String> = req.headers().keys().map(|k| k.as_str().to_string()).collect();
                        let v: serde_json::Value = serde_json::from_slice(&req.into_body().collect().await.unwrap().to_bytes()).unwrap();
                        let model = v["model"].as_str().unwrap().replace("-nothink", "");
                        let (n, ms) = (v["n"].as_u64().unwrap_or(3), v["ms"].as_u64().unwrap_or(50));
                        {
                            let mut f = state.lock().unwrap();
                            *f.in_flight.entry(model.clone()).or_default() += 1;
                            let total: u32 = f.in_flight.values().sum();
                            f.max_in_flight = f.max_in_flight.max(total);
                            if f.in_flight.values().filter(|&&c| c > 0).count() > 1 {
                                f.both_models_at_once = true;
                            }
                            f.headers.push(names);
                            f.starts.push(v["tag"].as_str().unwrap_or("").to_string());
                        }
                        let leave = Leave(state.clone(), model);
                        let stream = futures_stream(n, ms, leave);
                        let body: B = stream.boxed();
                        let mut r = Response::new(body);
                        r.headers_mut().insert("content-type", "text/event-stream".parse().unwrap());
                        Ok(r)
                    }
                });
                let _ = http1::Builder::new().serve_connection(TokioIo::new(s), svc).await;
            });
        }
    });
    addr
}

fn futures_stream(n: u64, ms: u64, leave: Leave) -> ChanBody {
    let (tx, rx) = tokio::sync::mpsc::channel::<Bytes>(1);
    tokio::spawn(async move {
        let _leave = leave;
        for i in 0..n {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            if tx.send(Bytes::from(format!("data: {i}\n\n"))).await.is_err() {
                return;
            }
        }
        let _ = tx.send(Bytes::from_static(b"data: [DONE]\n\n")).await;
    });
    ChanBody(rx)
}

struct ChanBody(tokio::sync::mpsc::Receiver<Bytes>);
impl hyper::body::Body for ChanBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;
    fn poll_frame(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        self.0.poll_recv(cx).map(|o| o.map(|b| Ok(Frame::data(b))))
    }
}

async fn start(status_peers: Vec<&str>, cfg: Config) -> (SocketAddr, Arc<Mutex<Fake>>) {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let up = fake_llama(fake.clone()).await;
    let s = Settings {
        upstream: format!("http://{up}"),
        keys: vec!["k".into()],
        models: Models::parse(INI),
        rules: Rules { webui: "127.0.0.1".parse().unwrap(), interactive_peers: vec!["127.0.0.1".parse().unwrap()], background_models: vec![], api_proxy: "127.0.0.2".parse().unwrap(), trusted: vec!["127.0.0.1".parse().unwrap()] },
        status_peers: status_peers.iter().map(|p| p.parse().unwrap()).collect(),
        cfg,
        max_body: 1 << 20,
        current: Some("main".into()),
        comfy: None,
        image_rules: llama_queue::imageblock::Source::Fixed(None),
        coding: None,
    };
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(proxy::serve(App::new(s), l));
    (addr, fake)
}

/// Raw HTTP/1.1, so a test can hang up at any point.
async fn send(addr: SocketAddr, body: &str, extra: &str) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    s
}

async fn read_all(mut s: TcpStream) -> String {
    let mut out = vec![];
    s.read_to_end(&mut out).await.unwrap();
    String::from_utf8_lossy(&out).to_string()
}

async fn get(addr: SocketAddr, path: &str, extra: &str) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n{extra}Connection: close\r\n\r\n").as_bytes()).await.unwrap();
    read_all(s).await
}

fn req(model: &str, tag: &str, n: u64, ms: u64) -> String {
    format!(r#"{{"model":"{model}","tag":"{tag}","n":{n},"ms":{ms},"messages":[]}}"#)
}

#[tokio::test(flavor = "multi_thread")]
async fn streams_through_and_keeps_identity_away_from_llama() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let t = Instant::now();
    let mut s = send(addr, &req("main", "a", 5, 200), "X-OpenWebUI-User-Email: a@example.org\r\nX-OpenWebUI-Chat-Id: c1\r\nX-Queue-User: me\r\n").await;
    let mut buf = [0u8; 4096];
    let mut got = String::new();
    while !got.contains("data: 0") {
        let n = s.read(&mut buf).await.unwrap();
        assert!(n > 0, "closed early: {got}");
        got.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(t.elapsed() < Duration::from_millis(700), "first chunk only after {:?}: not streamed", t.elapsed());
    let rest = read_all(s).await;
    assert!(rest.contains("data: 4") && rest.contains("[DONE]"), "{rest}");
    assert!(got.contains("text/event-stream"), "{got}");
    let h = fake.lock().unwrap().headers[0].clone();
    assert!(h.iter().all(|n| !n.starts_with("x-openwebui-") && !n.starts_with("x-queue-")), "{h:?}");
    assert!(h.contains(&"authorization".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn never_more_than_the_slots_and_never_two_models() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let mut all = vec![];
    for i in 0..6 {
        all.push(tokio::spawn(async move { read_all(send(addr, &req("main", &format!("m{i}"), 3, 100), &format!("X-Queue-User: u{i}\r\n")).await).await }));
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    all.push(tokio::spawn(async move { read_all(send(addr, &req("unc", "u", 3, 100), "").await).await }));
    all.push(tokio::spawn(async move { read_all(send(addr, &req("main-nothink", "n", 3, 100), "").await).await }));
    for a in all {
        assert!(a.await.unwrap().contains("[DONE]"));
    }
    let f = fake.lock().unwrap();
    assert_eq!(f.max_in_flight, 3);
    assert!(!f.both_models_at_once);
    assert_eq!(f.starts.len(), 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_key_never_reaches_llama() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    let body = req("main", "x", 1, 1);
    s.write_all(format!("POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer nope\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    let out = read_all(s).await;
    assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    assert!(fake.lock().unwrap().starts.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn other_requests_pass_straight_through() {
    let (addr, _) = start(vec![], Config::default()).await;
    let out = get(addr, "/models", "").await;
    assert!(out.starts_with("HTTP/1.1 200") && out.contains("\"main\""), "{out}");
}

#[tokio::test(flavor = "multi_thread")]
async fn status_reads_never_load_a_model() {
    let (addr, fake) = start(vec![], Config::default()).await;
    assert!(get(addr, "/metrics?model=unc", "").await.starts_with("HTTP/1.1 200"));
    assert!(get(addr, "/slots?model=unc&autoload=true", "").await.starts_with("HTTP/1.1 200"));
    let seen = fake.lock().unwrap().starts.clone();
    assert_eq!(seen, vec!["GET /metrics?model=unc&autoload=false", "GET /slots?model=unc&autoload=false"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_cancels_the_running_answer() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let mut s = send(addr, &req("main", "long", 100, 100), "").await;
    let mut buf = [0u8; 1024];
    let _ = s.read(&mut buf).await.unwrap();
    assert_eq!(fake.lock().unwrap().in_flight["main"], 1);
    drop(s);
    let t = Instant::now();
    while fake.lock().unwrap().in_flight["main"] > 0 {
        assert!(t.elapsed() < Duration::from_secs(2), "upstream answer still running after the client left");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_while_waiting_leaves_the_queue() {
    let (addr, fake) = start(vec!["127.0.0.1"], Config::default()).await;
    let mut long = vec![];
    for i in 0..3 {
        long.push(send(addr, &req("main", &format!("l{i}"), 30, 100), &format!("X-Queue-User: u{i}\r\n")).await);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let w = send(addr, &req("main", "gone", 1, 1), "X-Queue-User: w\r\n").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(get(addr, "/queue/status", "").await.contains(r#""waiting":1"#));
    drop(w);
    let t = Instant::now();
    while !get(addr, "/queue/status", "").await.contains(r#""waiting":0"#) {
        assert!(t.elapsed() < Duration::from_secs(2), "a client that left still waits");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(long);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!fake.lock().unwrap().starts.contains(&"gone".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_info_only_for_ai_status_and_only_own_data() {
    let (addr, _) = start(vec![], Config::default()).await;
    assert!(get(addr, "/queue/status", "").await.starts_with("HTTP/1.1 403"));
    assert!(get(addr, "/queue/mine", "X-Queue-Viewer: a@example.org\r\n").await.starts_with("HTTP/1.1 403"));
    assert!(get(addr, "/queue/healthz", "").await.starts_with("HTTP/1.1 200"));

    let (addr, _) = start(vec!["127.0.0.1"], Config::default()).await;
    let mut hold = vec![];
    for i in 0..3 {
        hold.push(send(addr, &req("main", "h", 30, 100), &format!("X-Queue-User: h{i}\r\n")).await);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    hold.push(send(addr, &req("main", "b", 1, 1), "X-OpenWebUI-User-Email: b@example.org\r\n").await);
    tokio::time::sleep(Duration::from_millis(50)).await;
    hold.push(send(addr, &req("main", "a", 1, 1), "X-OpenWebUI-User-Email: A@Example.org\r\n").await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mine = get(addr, "/queue/mine", "X-Queue-Viewer: a@example.org\r\n").await;
    let body = mine.split("\r\n\r\n").nth(1).unwrap();
    let v: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(v["position"], 2, "{body}");
    assert_eq!(v.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), vec!["position", "running", "wait_s"]);
    let status = get(addr, "/queue/status", "").await;
    assert!(!status.contains("example.org") && !mine.contains("example.org"));
    let nobody = get(addr, "/queue/mine", "X-Queue-Viewer: c@example.org\r\n").await;
    assert!(nobody.contains(r#""position":0"#), "{nobody}");
}

/// Only the head of a POST with a huge Content-Length: an answer before any body byte proves the body is never read or held.
async fn head_only(addr: SocketAddr, auth: &str, len: usize) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\n{auth}Content-Type: application/json\r\nContent-Length: {len}\r\n\r\n").as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 4096];
    let n = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf)).await.expect("no answer before the body: the queue waits for it").unwrap();
    String::from_utf8_lossy(&buf[..n]).to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn unauthenticated_posts_are_refused_before_their_body_is_read() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let all: Vec<_> = (0..10).map(|i| tokio::spawn(async move { head_only(addr, if i % 2 == 0 { "Authorization: Bearer nope\r\n" } else { "" }, 50 << 20).await })).collect();
    for a in all {
        let out = a.await.unwrap();
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    }
    assert!(fake.lock().unwrap().starts.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_over_the_cap_are_refused_by_length_and_while_streaming() {
    let (addr, fake) = start(vec![], Config::default()).await;
    let out = head_only(addr, "Authorization: Bearer k\r\n", 50 << 20).await;
    assert!(out.starts_with("HTTP/1.1 413"), "{out}");
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").await.unwrap();
    let chunk = format!("{:x}\r\n{}\r\n", 64 << 10, "a".repeat(64 << 10));
    for _ in 0..40 {
        if s.write_all(chunk.as_bytes()).await.is_err() {
            break;
        }
    }
    let mut out = vec![];
    let _ = tokio::time::timeout(Duration::from_secs(3), s.read_to_end(&mut out)).await;
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 413"), "{out}");
    assert!(fake.lock().unwrap().starts.is_empty());
}
