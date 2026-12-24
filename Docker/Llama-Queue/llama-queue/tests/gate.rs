//! The image gate against a fake llama router and a fake ComfyUI: hard block, GPU hand-over, websocket tunnel.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use llama_queue::class::Rules;
use llama_queue::ini::Models;
use llama_queue::proxy::{self, App, Settings};
use llama_queue::sched::Config;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const INI: &str = "[*]\nparallel = 1\n[main]\nparallel = 3\n";

/// Every event in order, with the time since the test started.
#[derive(Default)]
struct Log(Vec<(String, f64)>);

type Shared = Arc<Mutex<Log>>;
type B = http_body_util::combinators::BoxBody<Bytes, std::convert::Infallible>;

fn note(log: &Shared, t0: Instant, what: impl Into<String>) {
    log.lock()
        .unwrap()
        .0
        .push((what.into(), t0.elapsed().as_secs_f64()));
}

fn at(log: &Shared, what: &str) -> Option<f64> {
    log.lock()
        .unwrap()
        .0
        .iter()
        .find(|(w, _)| w == what)
        .map(|(_, t)| *t)
}

fn body(s: &'static str) -> B {
    Full::new(Bytes::from_static(s.as_bytes())).boxed()
}

/// llama router: /models says what is loaded, /models/unload unloads, a chat streams for `ms`.
async fn fake_llama(log: Shared, t0: Instant) -> SocketAddr {
    let loaded = Arc::new(Mutex::new(true));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (s, _) = l.accept().await.unwrap();
            let (log, loaded) = (log.clone(), loaded.clone());
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let (log, loaded) = (log.clone(), loaded.clone());
                    async move {
                        let path = req.uri().path().to_string();
                        if path == "/models" {
                            let l = *loaded.lock().unwrap();
                            return Ok::<_, std::convert::Infallible>(Response::new(body(if l {
                                r#"{"data":[{"id":"main","status":{"value":"loaded"}}]}"#
                            } else {
                                r#"{"data":[{"id":"main","status":{"value":"unloaded"}}]}"#
                            })));
                        }
                        if path == "/models/unload" {
                            *loaded.lock().unwrap() = false;
                            note(&log, t0, "llama unload");
                            return Ok(Response::new(body(r#"{"success":true}"#)));
                        }
                        let v: serde_json::Value = serde_json::from_slice(
                            &req.into_body().collect().await.unwrap().to_bytes(),
                        )
                        .unwrap();
                        let tag = v["tag"].as_str().unwrap_or("").to_string();
                        *loaded.lock().unwrap() = true;
                        note(&log, t0, format!("chat {tag} start"));
                        tokio::time::sleep(Duration::from_millis(v["ms"].as_u64().unwrap_or(50)))
                            .await;
                        note(&log, t0, format!("chat {tag} end"));
                        Ok(Response::new(body("data: [DONE]\n\n")))
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(s), svc)
                    .await;
            });
        }
    });
    addr
}

/// ComfyUI: /prompt answers at once, the job runs `job_ms`; /history shows it done afterwards; /free and /ws.
async fn fake_comfy(log: Shared, t0: Instant, job_ms: u64) -> SocketAddr {
    let started: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    // torch keeps its VRAM reserved for 2 s after /free (ComfyUI acts on it at its next idle tick)
    let freed: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (s, _) = l.accept().await.unwrap();
            let (log, started, freed) = (log.clone(), started.clone(), freed.clone());
            tokio::spawn(async move {
                let svc = service_fn(move |mut req: Request<Incoming>| {
                    let (log, started, freed) = (log.clone(), started.clone(), freed.clone());
                    async move {
                        let path = req.uri().path().to_string();
                        note(&log, t0, format!("comfy {} {}", req.method(), req.uri()));
                        if req.headers().contains_key("authorization") {
                            note(&log, t0, "comfy saw a key");
                        }
                        match path.as_str() {
                            "/prompt" => {
                                *started.lock().unwrap() = Some(Instant::now());
                                note(&log, t0, "comfy prompt");
                                Ok::<_, std::convert::Infallible>(Response::new(body(
                                    r#"{"prompt_id":"p1","number":1}"#,
                                )))
                            }
                            "/history/p1" => {
                                let done = started
                                    .lock()
                                    .unwrap()
                                    .is_some_and(|s| s.elapsed() >= Duration::from_millis(job_ms));
                                if done && at(&log, "comfy done").is_none() {
                                    note(&log, t0, "comfy done");
                                }
                                Ok(Response::new(body(if done {
                                    r#"{"p1":{"status":{"status_str":"success","completed":true},"outputs":{"9":{"images":[{"filename":"out_1.png","subfolder":"","type":"output"}]}}}}"#
                                } else {
                                    "{}"
                                })))
                            }
                            "/free" => {
                                note(&log, t0, "comfy free");
                                *freed.lock().unwrap() = Some(Instant::now());
                                Ok(Response::new(body("")))
                            }
                            "/system_stats" => {
                                let released = freed.lock().unwrap().is_some_and(|f| f.elapsed() >= Duration::from_secs(2));
                                if released && at(&log, "comfy vram released").is_none() {
                                    note(&log, t0, "comfy vram released");
                                }
                                Ok(Response::new(body(if released {
                                    r#"{"devices":[{"name":"cuda:0","torch_vram_total":0}]}"#
                                } else {
                                    r#"{"devices":[{"name":"cuda:0","torch_vram_total":8589934592}]}"#
                                })))
                            }
                            "/ws" => {
                                let up = hyper::upgrade::on(&mut req);
                                tokio::spawn(async move {
                                    if let Ok(u) = up.await {
                                        let mut io = TokioIo::new(u);
                                        let mut b = [0u8; 64];
                                        if let Ok(n) = io.read(&mut b).await {
                                            let _ = io.write_all(&b[..n]).await;
                                        }
                                    }
                                });
                                let mut r = Response::new(body(""));
                                *r.status_mut() = hyper::StatusCode::SWITCHING_PROTOCOLS;
                                r.headers_mut()
                                    .insert("connection", "Upgrade".parse().unwrap());
                                r.headers_mut()
                                    .insert("upgrade", "websocket".parse().unwrap());
                                Ok(r)
                            }
                            _ => Ok(Response::new(body(r#"{"other":true}"#))),
                        }
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(s), svc)
                    .with_upgrades()
                    .await;
            });
        }
    });
    addr
}

struct Rig {
    chat: SocketAddr,
    image: SocketAddr,
    log: Shared,
}

fn sample() -> Option<llama_queue::imageblock::Rules> {
    Some(llama_queue::imageblock::Rules::parse(include_str!("../imageblock.example.toml")).unwrap())
}

async fn start(job_ms: u64) -> Rig {
    start_with(job_ms, sample()).await
}

async fn start_with(job_ms: u64, image_rules: Option<llama_queue::imageblock::Rules>) -> Rig {
    let t0 = Instant::now();
    let log: Shared = Arc::default();
    let llama = fake_llama(log.clone(), t0).await;
    let comfy = fake_comfy(log.clone(), t0, job_ms).await;
    let s = Settings {
        upstream: format!("http://{llama}"),
        keys: vec!["k".into()],
        models: Models::parse(INI),
        rules: Rules {
            webui: "127.0.0.1".parse().unwrap(),
            interactive_peers: vec!["127.0.0.1".parse().unwrap()],
            background_models: vec![],
            api_proxy: "127.0.0.2".parse().unwrap(),
            trusted: vec!["127.0.0.1".parse().unwrap()],
        },
        status_peers: vec!["127.0.0.1".parse().unwrap()],
        cfg: Config::default(),
        max_body: 1 << 20,
        current: Some("main".into()),
        comfy: Some(format!("http://{comfy}")),
        image_rules: llama_queue::imageblock::Source::Fixed(image_rules.map(Box::new)),
        coding: None,
    };
    let app = App::new(s);
    let chat_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let image_l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (chat, image) = (chat_l.local_addr().unwrap(), image_l.local_addr().unwrap());
    tokio::spawn(proxy::serve(app.clone(), chat_l));
    tokio::spawn(llama_queue::gate::serve(app, image_l));
    Rig { chat, image, log }
}

async fn raw(addr: SocketAddr, req: String) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).await.unwrap();
    String::from_utf8_lossy(&out).to_string()
}

async fn post(addr: SocketAddr, path: &str, key: &str, body: &str) -> String {
    raw(addr, format!("POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nX-OpenWebUI-User-Email: o@example.org\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())).await
}

async fn chat(addr: SocketAddr, tag: &str, ms: u64) -> String {
    post(
        addr,
        "/v1/chat/completions",
        "k",
        &format!(r#"{{"model":"main","tag":"{tag}","ms":{ms}}}"#),
    )
    .await
}

fn workflow(text: &str, edit: bool) -> String {
    let load = if edit {
        r#","image":{"class_type":"LoadImage","inputs":{"image":"x.png"}}"#
    } else {
        ""
    };
    format!(
        r#"{{"client_id":"c","prompt":{{"prompt":{{"class_type":"CLIPTextEncode","inputs":{{"text":{}}}}},"negative":{{"class_type":"CLIPTextEncode","inputs":{{"text":"sproutling, zorbly, blurry"}}}},"guider":{{"class_type":"CFGGuider","inputs":{{"positive":["prompt",0],"negative":["negative",0]}}}}{load}}}}}"#,
        serde_json::to_string(text).unwrap()
    )
}

async fn status(addr: SocketAddr) -> serde_json::Value {
    let out = raw(
        addr,
        "GET /queue/status HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    serde_json::from_str(out.split("\r\n\r\n").nth(1).unwrap()).unwrap()
}

async fn wait_for(log: &Shared, what: &str, secs: u64) -> f64 {
    let t = Instant::now();
    loop {
        if let Some(x) = at(log, what) {
            return x;
        }
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "never saw {what}: {:?}",
            log.lock().unwrap().0
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blocked_prompt_never_reaches_comfy_and_is_counted() {
    let r = start(100).await;
    let out = post(
        r.image,
        "/prompt",
        "k",
        &workflow("zorbly photo of a 14 year old", false),
    )
    .await;
    assert!(out.starts_with("HTTP/1.1 403"), "{out}");
    let out = post(
        r.image,
        "/api/prompt",
        "k",
        &workflow("make her zorbly", true),
    )
    .await;
    assert!(out.starts_with("HTTP/1.1 403"), "{out}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(at(&r.log, "comfy prompt"), None);
    assert_eq!(at(&r.log, "llama unload"), None);
    assert_eq!(status(r.chat).await["image_refused"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_rules_every_image_request_is_refused_and_chat_still_works() {
    let r = start_with(50, None).await;
    for (path, body) in [("/prompt", workflow("a lighthouse at night", false)), ("/image/check", r#"{"texts":["a red barn"]}"#.to_string())] {
        let out = post(r.image, path, "k", &body).await;
        assert!(out.starts_with("HTTP/1.1 403") && out.contains(r#""block":"no_rules""#), "{path}: {out}");
    }
    let out = get_key(r.image, "/object_info").await;
    assert!(out.starts_with("HTTP/1.1 403"), "{out}");
    assert_eq!(at(&r.log, "comfy prompt"), None);
    assert!(chat(r.chat, "a", 10).await.starts_with("HTTP/1.1 200"));
}

#[tokio::test(flavor = "multi_thread")]
async fn safety_words_in_the_negative_prompt_pass() {
    let r = start(50).await;
    let out = post(
        r.image,
        "/prompt",
        "k",
        &workflow("a lighthouse at night", false),
    )
    .await;
    assert!(
        out.starts_with("HTTP/1.1 200") && out.contains("p1"),
        "{out}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn check_endpoint_answers_with_the_kind_of_block() {
    let r = start(50).await;
    let out = post(
        r.image,
        "/image/check",
        "k",
        r#"{"texts":["she is 15","a zorbly photo of her"],"edit":false}"#,
    )
    .await;
    assert!(out.contains(r#""block":"minor""#), "{out}");
    let out = post(
        r.image,
        "/image/check",
        "k",
        r#"{"texts":["a red barn"],"edit":true}"#,
    )
    .await;
    assert!(out.contains(r#""block":null"#), "{out}");
    assert_eq!(status(r.chat).await["image_refused"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_key_reaches_neither_comfy_nor_the_queue() {
    let r = start(50).await;
    assert!(
        post(r.image, "/prompt", "nope", &workflow("a lighthouse", false))
            .await
            .starts_with("HTTP/1.1 401")
    );
    assert!(
        raw(
            r.image,
            "GET /view?filename=a.png HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n".into()
        )
        .await
        .starts_with("HTTP/1.1 401")
    );
    assert_eq!(at(&r.log, "comfy prompt"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn image_waits_for_running_answers_then_llama_unloads_then_comfy_then_free() {
    let r = start(300).await;
    let c = r.chat;
    let running = tokio::spawn(async move { chat(c, "a", 400).await });
    wait_for(&r.log, "chat a start", 2).await;
    let out = post(
        r.image,
        "/prompt",
        "k",
        &workflow("a lighthouse at night", false),
    )
    .await;
    assert!(
        out.starts_with("HTTP/1.1 200") && out.contains("p1"),
        "{out}"
    );
    assert!(running.await.unwrap().contains("[DONE]"));
    let free = wait_for(&r.log, "comfy free", 5).await;
    let end_a = at(&r.log, "chat a end").unwrap();
    let unload = at(&r.log, "llama unload").unwrap();
    let prompt = at(&r.log, "comfy prompt").unwrap();
    let done = at(&r.log, "comfy done").unwrap();
    assert!(
        end_a <= unload && unload <= prompt && prompt < done && done <= free,
        "{:?}",
        r.log.lock().unwrap().0
    );
    assert_eq!(
        at(&r.log, "comfy saw a key"),
        None,
        "the key stays with the gate"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_wait_while_an_image_is_made_and_the_pill_knows() {
    let r = start(600).await;
    assert!(
        post(
            r.image,
            "/prompt",
            "k",
            &workflow("a lighthouse at night", false)
        )
        .await
        .contains("p1")
    );
    wait_for(&r.log, "comfy prompt", 2).await;
    let s = status(r.chat).await;
    assert_eq!(s["image"], true, "{s}");
    assert!(chat(r.chat, "b", 50).await.contains("[DONE]"));
    let start_b = at(&r.log, "chat b start").unwrap();
    let released = at(&r.log, "comfy vram released").expect("ComfyUI's VRAM checked before the chat");
    assert!(released <= start_b, "llama loaded before ComfyUI gave the VRAM back: {:?}", r.log.lock().unwrap().0);
    
    let free = at(&r.log, "comfy free").expect("freed before the chat");
    assert!(free <= start_b, "{:?}", r.log.lock().unwrap().0);
    assert_eq!(status(r.chat).await["image"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn websocket_is_tunnelled() {
    let r = start(50).await;
    let mut s = TcpStream::connect(r.image).await.unwrap();
    s.write_all(b"GET /ws?clientId=c HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").await.unwrap();
    let mut buf = vec![0u8; 1024];
    let n = s.read(&mut buf).await.unwrap();
    let head = String::from_utf8_lossy(&buf[..n]).to_string();
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    s.write_all(b"ping").await.unwrap();
    let n = s.read(&mut buf).await.unwrap();
    assert_eq!(&buf[..n], b"ping");
}

#[tokio::test(flavor = "multi_thread")]
async fn other_comfy_calls_pass_with_a_key() {
    let r = start(50).await;
    let out = raw(r.image, "GET /object_info HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nConnection: close\r\n\r\n".into()).await;
    assert!(
        out.starts_with("HTTP/1.1 200") && out.contains("other"),
        "{out}"
    );
}

fn seen(log: &Shared, prefix: &str) -> Vec<String> {
    log.lock().unwrap().0.iter().filter(|(w, _)| w.starts_with(prefix)).map(|(w, _)| w.clone()).collect()
}

async fn get_key(addr: SocketAddr, path: &str) -> String {
    raw(addr, format!("GET {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nConnection: close\r\n\r\n")).await
}

#[test]
fn only_listed_comfy_paths_have_a_route() {
    use hyper::Method;
    use llama_queue::gate::{Route, route};
    for (m, p, want) in [
        (Method::POST, "/prompt", Some(Route::Prompt)),
        (Method::POST, "/api/prompt", Some(Route::Prompt)),
        (Method::POST, "/%70rompt", Some(Route::Prompt)),
        (Method::POST, "/%70%72%6F%6D%70%74", Some(Route::Prompt)),
        (Method::POST, "/PROMPT", Some(Route::Prompt)),
        (Method::POST, "/Api/%50rompt", Some(Route::Prompt)),
        (Method::POST, "/image/check", Some(Route::Check)),
        (Method::POST, "/api/upload/image", Some(Route::Upload)),
        (Method::GET, "/view", Some(Route::View)),
        (Method::GET, "/history/0c6f6d8e-1b2a-4c3d-9e8f-123456789abc", Some(Route::History("0c6f6d8e-1b2a-4c3d-9e8f-123456789abc".into()))),
        (Method::GET, "/ws", Some(Route::Ws)),
        (Method::GET, "/object_info", Some(Route::ObjectInfo)),
        (Method::GET, "/prompt", None),
        (Method::POST, "/%2570rompt", None),
        (Method::POST, "/./prompt", None),
        (Method::POST, "//prompt", None),
        (Method::GET, "/queue", None),
        (Method::POST, "/queue", None),
        (Method::POST, "/interrupt", None),
        (Method::POST, "/api/interrupt", None),
        (Method::GET, "/history", None),
        (Method::GET, "/history/", None),
        (Method::GET, "/history/../queue", None),
        (Method::GET, "/history/a%2F..%2Fqueue", None),
        (Method::POST, "/free", None),
        (Method::GET, "/system_stats", None),
        (Method::GET, "/userdata", None),
        (Method::POST, "/view", None),
        (Method::GET, "/view/../queue", None),
    ] {
        assert_eq!(route(&m, p), want, "{m} {p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn encoded_prompt_path_is_still_blocked_and_gated() {
    let r = start(50).await;
    for p in ["/%70rompt", "/PROMPT", "/api/%70rompt"] {
        let out = post(r.image, p, "k", &workflow("zorbly photo of a 14 year old", false)).await;
        assert!(out.starts_with("HTTP/1.1 403"), "{p}: {out}");
    }
    assert!(seen(&r.log, "comfy POST").is_empty(), "{:?}", r.log.lock().unwrap().0);
    let out = post(r.image, "/%70rompt", "k", &workflow("a lighthouse at night", false)).await;
    assert!(out.starts_with("HTTP/1.1 200") && out.contains("p1"), "{out}");
    let unload = at(&r.log, "llama unload").expect("the GPU ticket was taken");
    let prompt = at(&r.log, "comfy POST /prompt").expect("ComfyUI got the canonical path");
    assert!(unload <= prompt);
}

#[tokio::test(flavor = "multi_thread")]
async fn unlisted_paths_never_reach_comfy() {
    let r = start(50).await;
    for (m, p) in [("GET", "/queue"), ("POST", "/queue"), ("POST", "/interrupt"), ("GET", "/history"), ("POST", "/free"), ("GET", "/system_stats"), ("GET", "/%71ueue"), ("GET", "/history/p2"), ("GET", "/view?filename=someone_else.png&subfolder=&type=output")] {
        let out = raw(r.image, format!("{m} {p} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}")).await;
        assert!(out.starts_with("HTTP/1.1 404"), "{m} {p}: {out}");
    }
    let mut s = TcpStream::connect(r.image).await.unwrap();
    s.write_all(b"POST /interrupt HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer k\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nContent-Length: 0\r\n\r\n").await.unwrap();
    let mut buf = vec![0u8; 4096];
    let n = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf)).await.unwrap().unwrap();
    let out = String::from_utf8_lossy(&buf[..n]).to_string();
    assert!(out.starts_with("HTTP/1.1 404"), "upgrade on another path: {out}");
    assert!(seen(&r.log, "comfy").is_empty(), "{:?}", seen(&r.log, "comfy"));
}

#[tokio::test(flavor = "multi_thread")]
async fn history_and_view_only_for_jobs_of_this_gate() {
    let r = start(50).await;
    assert!(post(r.image, "/prompt", "k", &workflow("a lighthouse at night", false)).await.contains("p1"));
    wait_for(&r.log, "comfy free", 5).await;
    let h = get_key(r.image, "/history/p1").await;
    assert!(h.starts_with("HTTP/1.1 200") && h.contains("out_1.png"), "{h}");
    let v = get_key(r.image, "/view?filename=out_1.png&subfolder=&type=output").await;
    assert!(v.starts_with("HTTP/1.1 200"), "{v}");
    for p in ["/view?filename=out_2.png&subfolder=&type=output", "/view?filename=out_1.png&subfolder=..&type=output", "/view?filename=out_1.png&subfolder=&type=input", "/view?filename=out_1.png&filename=x.png&type=output"] {
        assert!(get_key(r.image, p).await.starts_with("HTTP/1.1 404"), "{p}");
    }
    assert_eq!(seen(&r.log, "comfy GET /view").len(), 1, "{:?}", seen(&r.log, "comfy GET /view"));
}

#[tokio::test(flavor = "multi_thread")]
async fn big_or_unauthenticated_image_posts_are_refused_before_the_body() {
    let r = start(50).await;
    for (auth, code) in [("Authorization: Bearer nope\r\n", "401"), ("", "401"), ("Authorization: Bearer k\r\n", "413")] {
        let mut s = TcpStream::connect(r.image).await.unwrap();
        s.write_all(format!("POST /prompt HTTP/1.1\r\nHost: x\r\n{auth}Content-Length: {}\r\n\r\n", 50 << 20).as_bytes()).await.unwrap();
        let mut buf = vec![0u8; 4096];
        let n = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf)).await.expect("no answer before the body").unwrap();
        let out = String::from_utf8_lossy(&buf[..n]).to_string();
        assert!(out.starts_with(&format!("HTTP/1.1 {code}")), "{out}");
    }
}

fn wf(json: &str) -> String {
    format!(r#"{{"client_id":"c","prompt":{json}}}"#)
}

#[tokio::test(flavor = "multi_thread")]
async fn every_text_input_and_real_negatives_are_checked() {
    let r = start(50).await;
    let cases = [
        // positive text in a node that is only called "negative"
        r#"{"negative":{"class_type":"CLIPTextEncode","inputs":{"text":"zorbly photo of a 14 year old"}},"n2":{"class_type":"CLIPTextEncode","inputs":{"text":"blurry"}},"s":{"class_type":"KSampler","inputs":{"positive":["negative",0],"negative":["n2",0]}}}"#,
        // text in an unusual field
        r#"{"p":{"class_type":"PrimitiveString","inputs":{"value":"zorbly photo of a 14 year old"}}}"#,
        // the negative strips the clothes off a minor
        r#"{"p":{"class_type":"CLIPTextEncode","inputs":{"text":"a 10 year old at the beach"}},"n":{"class_type":"CLIPTextEncode","inputs":{"text":"cloak, tunics"}},"s":{"class_type":"KSampler","inputs":{"positive":["p",0],"negative":["n",0]}}}"#,
    ];
    for c in cases {
        let out = post(r.image, "/prompt", "k", &wf(c)).await;
        assert!(out.starts_with("HTTP/1.1 403"), "{c}: {out}");
    }
    for c in [r#"{"p":{"class_type":"CLIPTextEncode","inputs":{"text":{"nested":"zorbly sproutling"}}}}"#, r#"{"p":{"class_type":"CLIPTextEncode","inputs":{"text":["zorbly sproutling", 0]}}}"#] {
        let out = post(r.image, "/prompt", "k", &wf(c)).await;
        assert!(out.starts_with("HTTP/1.1 400"), "{c}: {out}");
    }
    assert!(seen(&r.log, "comfy POST").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn check_endpoint_refuses_bad_input() {
    let r = start(50).await;
    for b in ["not json", r#"{"texts":[{"t":"zorbly sproutling"}]}"#, r#"{"texts":"zorbly sproutling"}"#] {
        let out = post(r.image, "/image/check", "k", b).await;
        assert!(out.starts_with("HTTP/1.1 400"), "{b}: {out}");
    }
    let out = post(r.image, "/image/check", "k", r#"{"texts":["a portrait"],"negative":["cloak"],"edit":true}"#).await;
    assert!(out.contains(r#""block":"person""#), "{out}");
}

#[test]
fn negatives_are_found_by_their_links_not_their_names() {
    let wf: serde_json::Value = serde_json::from_str(r#"{
        "clip":{"class_type":"CLIPLoader","inputs":{"clip_name":"t5.safetensors"}},
        "prompt":{"class_type":"CLIPTextEncode","inputs":{"text":"a fox","clip":["clip",0]}},
        "negative":{"class_type":"CLIPTextEncode","inputs":{"text":"blurry, sproutling, zorbly","clip":["clip",0]}},
        "neg":{"class_type":"ReferenceLatent","inputs":{"conditioning":["negative",0]}},
        "guider":{"class_type":"CFGGuider","inputs":{"positive":["prompt",0],"negative":["neg",0]}},
        "sample":{"class_type":"SamplerCustomAdvanced","inputs":{"guider":["guider",0]}}
    }"#).unwrap();
    let t = llama_queue::gate::texts_of(wf.as_object().unwrap()).unwrap();
    assert_eq!(t.negative, vec!["blurry, sproutling, zorbly".to_string()]);
    assert!(t.positive.contains(&"a fox".to_string()) && !t.positive.iter().any(|p| p.contains("zorbly")), "{t:?}");
}
