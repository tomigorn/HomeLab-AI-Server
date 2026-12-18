//! ai-idle: one idle check of ai-server (systemd timer, every minute). Powers off after IDLE_MINUTES without any busy signal.
//! Config: /etc/ai-idle.conf (KEY=value). Verdict for Prometheus: METRICS_FILE. State (last busy time, token counter): STATE_FILE.
#![forbid(unsafe_code)]

mod verdict;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use verdict::Busy;

const LOCAL: [u8; 4] = [127, 0, 0, 1];
const TIMEOUT: Duration = Duration::from_secs(5);

struct Conf(HashMap<String, String>);

impl Conf {
    fn load(path: &str) -> Conf {
        let mut m = HashMap::new();
        if let Ok(t) = std::fs::read_to_string(path) {
            for l in t.lines() {
                let l = l.trim();
                if l.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = l.split_once('=') {
                    let v = v.split(" #").next().unwrap_or(v).trim().trim_matches('"');
                    m.insert(k.trim().to_string(), v.to_string());
                }
            }
        }
        Conf(m)
    }

    fn get(&self, k: &str, d: &str) -> String {
        self.0.get(k).cloned().unwrap_or_else(|| d.to_string())
    }

    fn num(&self, k: &str, d: u64) -> u64 {
        self.0.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn boot_time() -> u64 {
    std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("btime ").and_then(|v| v.trim().parse().ok())))
        .unwrap_or(0)
}

/// (age in seconds, cmdline) of every process.
fn processes() -> Vec<(u64, String)> {
    let uptime: f64 = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next()?.parse().ok()).unwrap_or(0.0);
    let Ok(dir) = std::fs::read_dir("/proc") else { return vec![] };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|e| {
            let cmd = std::fs::read(e.path().join("cmdline")).ok()?;
            let age = std::fs::read_to_string(e.path().join("stat")).ok().and_then(|st| verdict::process_age(&st, uptime)).unwrap_or(0);
            Some((age, String::from_utf8_lossy(&cmd).replace('\0', " ").trim().to_string()))
        })
        .collect()
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
}

/// Plain HTTP GET on the loopback; body of a 200 answer (chunked or not).
fn http_get(host: [u8; 4], port: u16, path: &str, key: Option<&str>) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&(host, port).into(), TIMEOUT).ok()?;
    s.set_read_timeout(Some(TIMEOUT)).ok()?;
    s.set_write_timeout(Some(TIMEOUT)).ok()?;
    let auth = key.map(|k| format!("Authorization: Bearer {k}\r\n")).unwrap_or_default();
    write!(s, "GET {path} HTTP/1.1\r\nHost: {}.{}.{}.{}:{port}\r\n{auth}User-Agent: ai-idle\r\nConnection: close\r\n\r\n", host[0], host[1], host[2], host[3]).ok()?;
    let mut buf = Vec::new();
    s.take(4 << 20).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if head.split_whitespace().nth(1) != Some("200") {
        return None;
    }
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body;
        while let Some((size, tail)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).ok()?;
            if n == 0 || tail.len() < n {
                break;
            }
            out.push_str(&tail[..n]);
            rest = tail[n..].strip_prefix("\r\n").unwrap_or(&tail[n..]);
        }
        return Some(out);
    }
    Some(body.to_string())
}

fn read_state(path: &str) -> HashMap<String, u64> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('=').and_then(|(k, v)| Some((k.to_string(), v.trim().parse().ok()?))))
        .collect()
}

fn write_atomic(path: &str, text: &str) {
    if let Some(dir) = Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = format!("{path}.tmp");
    if std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).is_err() {
        let _ = std::fs::remove_file(&tmp);
        eprintln!("could not write {path}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("ai-idle [--dry-run] [--conf FILE]: one idle check; powers ai-server off after IDLE_MINUTES idle (unless DRY_RUN=1).\nNext: journalctl -u ai-idle -n 20, cat /run/ai-idle.prom");
        return;
    }
    let conf_path = args.iter().position(|a| a == "--conf").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| "/etc/ai-idle.conf".into());
    let c = Conf::load(&conf_path);
    let dry_run = c.get("DRY_RUN", "1") != "0" || args.iter().any(|a| a == "--dry-run");
    let limit = c.num("IDLE_MINUTES", 30) * 60;
    let state_path = c.get("STATE_FILE", "/run/ai-idle/state");
    let metrics_path = c.get("METRICS_FILE", "/run/ai-idle.prom");
    let t = now();
    let boot = boot_time();
    let state = read_state(&state_path);
    let mut busy = Busy::default();

    let keep = c.get("KEEP_AWAKE_FILE", "/etc/ai-keep-awake");
    let keep_age = std::fs::metadata(&keep).ok().map(|m| m.modified().ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(0));
    let keep_max = c.num("KEEP_AWAKE_MAX_HOURS", 12) * 3600;
    let keep_state = verdict::keep_awake(keep_age, keep_max);
    match keep_state {
        verdict::KeepAwake::Active => busy.set("inhibit", "keep-awake file"),
        verdict::KeepAwake::Stale => println!("{keep} is {} h old (over KEEP_AWAKE_MAX_HOURS={}): ignored; touch it again to renew", keep_age.unwrap_or(0) / 3600, keep_max / 3600),
        verdict::KeepAwake::Absent => {}
    }

    let n = verdict::ssh_sessions(&processes(), c.num("SSH_MIN_SECONDS", 10));
    if n > 0 {
        busy.set("ssh", format!("{n} ssh session(s)"));
    }

    let base = c.get("BASE_CONTAINERS", "llama-server open-webui");
    let base: Vec<&str> = base.split_whitespace().collect();
    match run("docker", &["ps", "--format", "{{.Names}}"]) {
        Some(names) => {
            let extra = verdict::extra_containers(&names, &base);
            if !extra.is_empty() {
                busy.set("containers", extra.join(","));
            }
        }
        None => busy.set("probe_error", "docker ps failed"),
    }

    let mut counter_now = state.get("llama_counter").copied();
    let key = std::fs::read_to_string(c.get("LLAMA_KEY_FILE", "/home/ai/HomeLab-AI-Server/Docker/Llama-Cpp/secrets/api-keys"))
        .ok()
        .and_then(|k| k.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string));
    let port = c.num("LLAMA_PORT", 8080) as u16;
    match key.as_deref().and_then(|k| http_get(LOCAL, port, "/v1/models", Some(k)).map(|b| (k, b))) {
        Some((k, body)) => {
            let mut total = 0.0;
            let mut active = 0.0;
            for (id, _) in verdict::models(&body).into_iter().filter(|(_, s)| s == "loaded") {
                match http_get(LOCAL, port, &format!("/metrics?model={id}"), Some(k)).as_deref().and_then(verdict::llama_metrics) {
                    Some((a, tok)) => {
                        active += a;
                        total += tok;
                    }
                    None => busy.set("probe_error", format!("llama metrics of {id}")),
                }
            }
            let total = total as u64;
            if active > 0.0 {
                busy.set("llama", "request in flight");
            } else if state.get("llama_counter").is_some_and(|&p| p != total) {
                busy.set("llama", "tokens processed since the last check");
            }
            counter_now = Some(total);
        }
        None => busy.set("probe_error", "llama /v1/models"),
    }

    // an open, visible tab polls /ai-status every 5 s; the ai-status service reports the age of the last poll, no ids
    let status_ip = c.get("STATUS_IP", "172.30.10.13");
    let ip: Option<[u8; 4]> = status_ip.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u8>>>().and_then(|v| v.try_into().ok());
    let seen = c.num("TAB_OPEN_SECONDS", 90);
    match ip.and_then(|ip| http_get(ip, c.num("STATUS_PORT", 8090) as u16, "/activity", None)).as_deref().and_then(|b| verdict::tab_open(b, seen)) {
        Some(true) => busy.set("webui", "a chat tab is open (status polled)"),
        Some(false) => {}
        None => busy.set("probe_error", "ai-status /activity not readable"),
    }

    let last_busy = if busy.any() { t } else { state.get("last_busy").copied().unwrap_or(boot).max(boot) };
    let (idle, off) = verdict::decide(t, last_busy, limit);
    let last = verdict::last_seen(&busy, &state, t);
    let mut st = format!("last_busy={last_busy}\nlast_run={t}\n");
    for (r, ts) in &last {
        st.push_str(&format!("last_{r}={ts}\n"));
    }
    if let Some(tok) = counter_now {
        st.push_str(&format!("llama_counter={tok}\n"));
    }
    write_atomic(&state_path, &st);
    write_atomic(&metrics_path, &(verdict::textfile(&busy, idle, limit, dry_run, boot, t, keep_state == verdict::KeepAwake::Stale) + &verdict::textfile_last_seen(&last)));

    let what = if busy.any() { format!("busy: {} ({})", busy.names().join(","), busy.details.join("; ")) } else { "idle".into() };
    println!("idle={}m/{}m {what}", idle / 60, limit / 60);
    if off {
        if dry_run {
            println!("WOULD power off (idle {} min, dry-run)", idle / 60);
        } else {
            println!("power off (idle {} min)", idle / 60);
            let _ = Command::new("systemctl").arg("poweroff").status();
        }
    }
}
