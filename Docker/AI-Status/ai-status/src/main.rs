use ai_status::activity::Activity;
use ai_status::source::{self, CpuSample};
use ai_status::status::{self, Inputs, Loaded, Status};
use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

/// Every open tab asks every 5 s; one collection serves all of them for this long.
const CACHE: Duration = Duration::from_secs(2);

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

struct State {
    client: reqwest::Client,
    llama: String,
    queue: String,
    key: String,
    dcgm: String,
    flag: String,
    proc_dir: String,
    cache: Mutex<Option<(Instant, Status)>>,
    cpu: Mutex<Option<(Instant, CpuSample, Option<f64>)>>,
    activity: std::sync::Mutex<Activity>,
}

impl State {
    async fn get(&self, url: &str, auth: bool) -> Option<String> {
        self.get_with(url, auth, None).await
    }

    async fn get_with(&self, url: &str, auth: bool, viewer: Option<&str>) -> Option<String> {
        let mut r = self.client.get(url);
        if auth {
            r = r.header("authorization", format!("Bearer {}", self.key));
        }
        if let Some(v) = viewer {
            r = r.header("x-queue-viewer", v);
        }
        let res = r.send().await.ok()?;
        if !res.status().is_success() {
            return None;
        }
        res.text().await.ok()
    }

    /// `autoload=false`: a status read never makes the router load a model (llama.cpp `is_autoload`).
    async fn loaded(&self, id: &str) -> Option<Loaded> {
        let q = format!("model={}&autoload=false", encode(id));
        let (slots_url, metrics_url) = (format!("{}/slots?{q}", self.llama), format!("{}/metrics?{q}", self.llama));
        let (slots, metrics) = tokio::join!(self.get(&slots_url, true), self.get(&metrics_url, true));
        Some(Loaded { id: id.to_string(), slots: source::parse_slots(&slots?)?, metrics: source::parse_metrics(&metrics?) })
    }

    /// (busy share of the physical cores, physical core count); None when the core count is unknown.
    async fn cpu_load(&self) -> (Option<f64>, Option<u32>) {
        let pct = self.cpu_pct().await;
        let read = |f: &str| std::fs::read_to_string(format!("{}/{f}", self.proc_dir)).ok();
        let logical = read("stat").and_then(|s| source::parse_logical_cpus(&s));
        let cores = read("cpuinfo").and_then(|s| source::parse_physical_cores(&s));
        match (pct, logical, cores) {
            (Some(p), Some(l), Some(c)) => (Some(source::core_pct(p, l, c)), Some(c)),
            (p, _, _) => (p, None),
        }
    }

    async fn cpu_pct(&self) -> Option<f64> {
        let read = || std::fs::read_to_string(format!("{}/stat", self.proc_dir)).ok().and_then(|s| source::parse_cpu(&s));
        let mut last = self.cpu.lock().await;
        match *last {
            Some((t, _, pct)) if t.elapsed() < Duration::from_secs(1) => pct,
            Some((_, old, prev)) => {
                let now = read()?;
                let pct = source::cpu_pct(old, now).or(prev);
                *last = Some((Instant::now(), now, pct));
                pct
            }
            None => {
                let a = read()?;
                tokio::time::sleep(Duration::from_millis(300)).await;
                let b = read()?;
                let pct = source::cpu_pct(a, b);
                *last = Some((Instant::now(), b, pct));
                pct
            }
        }
    }

    async fn collect(&self) -> Status {
        let models = self.get(&format!("{}/models", self.llama), true).await.and_then(|b| source::parse_models(&b));
        let queue = self.get(&format!("{}/queue/status", self.queue), false).await.and_then(|b| source::parse_queue(&b));
        let mut loaded = vec![];
        for m in models.iter().flatten().filter(|m| m.status == "loaded") {
            if let Some(l) = self.loaded(&m.id).await {
                loaded.push(l);
            }
        }
        let (gpu, (cpu_pct, cpu_cores)) = tokio::join!(self.get(&self.dcgm, false), self.cpu_load());
        let inputs = Inputs {
            models,
            loaded,
            gpu: gpu.and_then(|t| source::parse_dcgm(&t)),
            cpu_pct,
            cpu_cores,
            mem: std::fs::read_to_string(format!("{}/meminfo", self.proc_dir)).ok().and_then(|t| source::parse_meminfo(&t)),
            benchmark_flag: std::path::Path::new(&self.flag).exists(),
            queue,
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        status::build(&inputs, now)
    }

    /// The shared status (cached) plus the viewer's own queue place, asked per request and never cached.
    async fn status(&self, viewer: Option<&str>) -> Bytes {
        let mut st = {
            let mut cache = self.cache.lock().await;
            match cache.as_ref() {
                Some((t, s)) if t.elapsed() < CACHE => s.clone(),
                _ => {
                    let s = self.collect().await;
                    *cache = Some((Instant::now(), s.clone()));
                    s
                }
            }
        };
        if let Some(v) = viewer.filter(|v| !v.trim().is_empty()) {
            st.mine = self.get_with(&format!("{}/queue/mine", self.queue), false, Some(v)).await.and_then(|b| source::parse_mine(&b));
        }
        Bytes::from(serde_json::to_vec(&st).unwrap_or_default())
    }
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

type Reply = Response<Full<Bytes>>;

fn reply(code: StatusCode, kind: &str, body: Bytes) -> Reply {
    Response::builder()
        .status(code)
        .header("content-type", kind)
        .header("cache-control", "no-store")
        .body(Full::new(body))
        .unwrap_or_default()
}

async fn handle(st: Arc<State>, req: Request<Incoming>) -> Result<Reply, std::convert::Infallible> {
    Ok(match (req.method(), req.uri().path()) {
        (&Method::GET, "/ai-status") => {
            if let Ok(mut a) = st.activity.lock() {
                a.record(unix_now());
            }
            // set by Traefik's login check (client copies are removed there), passed on by the TLS proxy
            let viewer = req.headers().get("x-authentik-email").and_then(|v| v.to_str().ok()).map(str::to_string);
            reply(StatusCode::OK, "application/json", st.status(viewer.as_deref()).await)
        }
        // for the idle watcher on the host: counts only, never itself counted as a poll
        (&Method::GET, "/activity") => {
            let out = st.activity.lock().map(|a| a.out(unix_now())).unwrap_or_default();
            reply(StatusCode::OK, "application/json", Bytes::from(serde_json::to_vec(&out).unwrap_or_default()))
        }
        (&Method::GET, "/healthz") => reply(StatusCode::OK, "text/plain", Bytes::from_static(b"ok\n")),
        (&Method::GET, _) => reply(StatusCode::NOT_FOUND, "text/plain", Bytes::from_static(b"not found\n")),
        _ => reply(StatusCode::METHOD_NOT_ALLOWED, "text/plain", Bytes::from_static(b"GET only\n")),
    })
}

fn serve() -> ExitCode {
    let key = match std::fs::read_to_string(env("LLAMA_KEY_FILE", "/run/secrets/api-keys")) {
        Ok(k) if !k.trim().is_empty() => k.lines().next().unwrap_or_default().trim().to_string(),
        _ => {
            eprintln!("llama API key file missing or empty");
            return ExitCode::FAILURE;
        }
    };
    let client = match reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(3)).build() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("http client: {e}");
            return ExitCode::FAILURE;
        }
    };
    let st = Arc::new(State {
        client,
        llama: env("LLAMA_URL", "http://172.30.10.10:8080"),
        queue: env("QUEUE_URL", "http://172.30.10.10:8080"),
        key,
        dcgm: env("DCGM_URL", "http://172.30.10.12:9400/metrics"),
        flag: env("BENCHMARK_FLAG", "/flags/benchmark"),
        proc_dir: env("PROC_DIR", "/proc"),
        cache: Mutex::new(None),
        cpu: Mutex::new(None),
        activity: std::sync::Mutex::new(Activity::default()),
    });
    let listen = env("LISTEN", "0.0.0.0:8090");
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    rt.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(&listen).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("bind {listen}: {e}");
                return ExitCode::FAILURE;
            }
        };
        eprintln!("ai-status listening on {listen}");
        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => return ExitCode::SUCCESS,
                acc = listener.accept() => {
                    let Ok((stream, _)) = acc else { continue };
                    let st = st.clone();
                    tokio::spawn(async move {
                        let svc = service_fn(move |req| handle(st.clone(), req));
                        let _ = http1::Builder::new().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(Duration::from_secs(10)).serve_connection(TokioIo::new(stream), svc).await;
                    });
                }
            }
        }
    })
}

/// Container healthcheck: the port answers.
fn health() -> ExitCode {
    let port = env("LISTEN", "0.0.0.0:8090").rsplit(':').next().unwrap_or("8090").to_string();
    let ok = TcpStream::connect(format!("127.0.0.1:{port}")).ok().and_then(|mut s| {
        s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").ok()?;
        let mut out = String::new();
        s.read_to_string(&mut out).ok()?;
        out.starts_with("HTTP/1.1 200").then_some(())
    });
    if ok.is_some() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => serve(),
        Some("health") => health(),
        Some(other) => {
            eprintln!("unknown command {other}; use serve or health");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn model_ids_are_query_safe() {
        assert_eq!(encode("qwen4-35b-a3b"), "qwen4-35b-a3b");
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
