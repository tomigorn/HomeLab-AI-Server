use llama_queue::class::Rules;
use llama_queue::coding::Config as Coding;
use llama_queue::imageblock::{Rules as ImageRules, Source, files};
use llama_queue::ini::Models;
use llama_queue::proxy::{self, App, Settings};
use llama_queue::sched::Config;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn ips(key: &str, default: &str) -> Result<Vec<IpAddr>, String> {
    env(key, default).split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.parse().map_err(|_| format!("{key}: bad address {s}"))).collect()
}

fn num(key: &str, default: f64) -> Result<f64, String> {
    std::env::var(key).map_or(Ok(default), |v| v.trim().parse().map_err(|_| format!("{key}: not a number")))
}

/// The loaded model at start (router /models); afterwards the queue knows it from its own admissions.
async fn loaded_model(upstream: &str, key: &str) -> Option<String> {
    use http_body_util::{BodyExt, Empty};
    let client = hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new()).build_http::<Empty<bytes::Bytes>>();
    let req = hyper::Request::get(format!("{upstream}/models")).header("authorization", format!("Bearer {key}")).body(Empty::new()).ok()?;
    let res = tokio::time::timeout(Duration::from_secs(5), client.request(req)).await.ok()?.ok()?;
    let body = res.into_body().collect().await.ok()?.to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&body).ok()?;
    v.get("data")?.as_array()?.iter().find(|m| m.pointer("/status/value").and_then(|s| s.as_str()) == Some("loaded"))?.get("id")?.as_str().map(str::to_string)
}

fn settings() -> Result<Settings, String> {
    let keys: Vec<String> = std::fs::read_to_string(env("LLAMA_KEY_FILE", "/run/secrets/api-keys"))
        .map_err(|_| "llama API key file missing".to_string())?
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if keys.is_empty() {
        return Err("llama API key file empty".into());
    }
    let ini_path = env("MODELS_INI", "/config/models.ini");
    let models = Models::parse(&std::fs::read_to_string(&ini_path).map_err(|_| format!("{ini_path} missing"))?);
    if models.slots().is_empty() {
        return Err(format!("{ini_path}: no models"));
    }
    let webui: IpAddr = env("WEBUI_PEER", "172.30.10.11").parse().map_err(|_| "WEBUI_PEER: bad address".to_string())?;
    let cfg = Config { max_wait_s: num("MAX_WAIT_S", 300.0)?, user_cap: num("USER_CAP", 2.0)? as u32, background_reserve: num("BACKGROUND_RESERVE", 1.0)? as u32, ..Config::default() };
    Ok(Settings {
        upstream: env("LLAMA_URL", "http://172.30.11.10:8080").trim_end_matches('/').to_string(),
        keys,
        models,
        rules: Rules {
            webui,
            interactive_peers: ips("INTERACTIVE_PEERS", "172.30.10.11,172.30.10.30")?,
            background_models: env("BACKGROUND_MODELS", "qwen3.8-flash-next,laguna-s-2.1").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            api_proxy: env("API_PROXY_PEER", "172.30.10.30").parse().map_err(|_| "API_PROXY_PEER: bad address".to_string())?,
            trusted: ips("TRUSTED_PEERS", "172.30.10.1,172.30.11.1,172.30.12.1")?,
        },
        status_peers: ips("STATUS_PEERS", "172.30.10.13")?,
        cfg,
        max_body: (num("MAX_BODY_MB", 16.0)? * 1024.0 * 1024.0) as usize,
        current: None,
        comfy: std::env::var("COMFY_URL").ok().map(|u| u.trim_end_matches('/').to_string()).filter(|u| !u.is_empty()),
        image_rules: Source::Path(rules_path()),
        coding: coding()?,
    })
}

/// `coding-auto`: builder and planner; off when CODING_PLANNER is empty.
fn coding() -> Result<Option<Coding>, String> {
    let d = Coding::default();
    let (builder, planner) = (env("CODING_BUILDER", &d.builder), env("CODING_PLANNER", &d.planner));
    Ok((!planner.is_empty()).then_some(Coding { builder, planner, quiet_s: num("CODING_QUIET_S", d.quiet_s)?, rounds: num("CODING_ROUNDS", f64::from(d.rounds))? as u8, ..d }))
}

fn rules_path() -> String {
    env("IMAGEBLOCK_RULES", "/config/imageblock/rules")
}

/// `llama-queue rules`: which files count and how many entries each list has, never the words.
fn rules() -> ExitCode {
    let path = rules_path();
    let loaded = files(std::path::Path::new(&path)).and_then(|f| ImageRules::load(&path).map(|r| (f, r)));
    match loaded {
        Ok((f, r)) => {
            println!("{} file(s) in {path}", f.len());
            f.iter().for_each(|p| println!("  {}", p.display()));
            r.counts().iter().for_each(|(n, c)| println!("{n:<14}{c:>6}{}", if *c == 0 { "  (empty: blocks nothing)" } else { "" }));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("not loaded, every picture is refused: {e}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> ExitCode {
    let mut s = match settings() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("config: {e}");
            return ExitCode::FAILURE;
        }
    };
    let listen = env("LISTEN", "0.0.0.0:8080");
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    rt.block_on(async move {
        s.current = loaded_model(&s.upstream, &s.keys[0]).await;
        let listener = match tokio::net::TcpListener::bind(&listen).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("bind {listen}: {e}");
                return ExitCode::FAILURE;
            }
        };
        eprintln!(
            "llama-queue on {listen} -> {}; models {:?}; loaded {:?}; max wait {} s, user cap {}, background reserve {}",
            s.upstream,
            s.models.slots(),
            s.current,
            s.cfg.max_wait_s,
            s.cfg.user_cap,
            s.cfg.background_reserve
        );
        let image = match &s.comfy {
            Some(comfy) => {
                let at = env("IMAGE_LISTEN", "0.0.0.0:8188");
                match tokio::net::TcpListener::bind(&at).await {
                    Ok(l) => {
                        eprintln!("image gate on {at} -> {comfy}");
                        Some(l)
                    }
                    Err(e) => {
                        eprintln!("bind {at}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            None => None,
        };
        if let Err(e) = s.image_rules.get() {
            eprintln!("image hard block: rules not loaded ({e}); every image request is refused, chat is not affected");
        }
        let app = App::new(s);
        if let Some(l) = image {
            tokio::spawn(llama_queue::gate::serve(app.clone(), l));
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => ExitCode::SUCCESS,
            _ = proxy::serve(app, listener) => ExitCode::SUCCESS,
        }
    })
}

/// Container healthcheck: the queue answers (it does not ask llama).
fn health() -> ExitCode {
    let port = env("LISTEN", "0.0.0.0:8080").rsplit(':').next().unwrap_or("8080").to_string();
    let ok = TcpStream::connect(format!("127.0.0.1:{port}")).ok().and_then(|mut s| {
        s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        s.write_all(b"GET /queue/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").ok()?;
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
        Some("rules") => rules(),
        Some(other) => {
            eprintln!("unknown command {other}; use serve, health or rules");
            ExitCode::FAILURE
        }
    }
}
