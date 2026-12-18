//! Pure parts of the idle check: parsing what the probes return and deciding.

pub const REASONS: [&str; 6] = ["inhibit", "ssh", "containers", "llama", "webui", "probe_error"];

/// One reason per busy signal, in REASONS order.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Busy {
    pub flags: [bool; 6],
    pub details: Vec<String>,
}

impl Busy {
    pub fn set(&mut self, reason: &str, detail: impl Into<String>) {
        if let Some(i) = REASONS.iter().position(|r| *r == reason) {
            self.flags[i] = true;
        }
        let d = detail.into();
        if !d.is_empty() {
            self.details.push(d);
        }
    }

    pub fn any(&self) -> bool {
        self.flags.iter().any(|f| *f)
    }

    pub fn names(&self) -> Vec<&'static str> {
        REASONS.iter().zip(self.flags).filter(|(_, f)| *f).map(|(r, _)| *r).collect()
    }
}

/// SSH sessions that count as use: interactive logins (`sshd-session: user@pts/N`, `sshd: user@pts/N` before OpenSSH 9.8) of any age, and commands (`user@notty`: deploys, builds) open at least `min_notty` seconds, so short monitoring pulls never count. Input: (age in seconds, cmdline).
pub fn ssh_sessions(procs: &[(u64, String)], min_notty: u64) -> usize {
    procs
        .iter()
        .filter(|(age, c)| {
            let c = c.trim_end_matches('\0').trim();
            let rest = c.strip_prefix("sshd-session: ").or_else(|| c.strip_prefix("sshd: "));
            match rest.and_then(|r| r.split_whitespace().next()) {
                Some(u) if u.contains("@pts/") => true,
                Some(u) if u.ends_with("@notty") => *age >= min_notty,
                _ => false,
            }
        })
        .count()
}

/// Seconds a process has run, from its `/proc/PID/stat` and the system uptime (start time in 100 Hz ticks, the x86_64 Linux USER_HZ).
pub fn process_age(stat: &str, uptime: f64) -> Option<u64> {
    let start: f64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
    Some((uptime - start / 100.0).max(0.0) as u64)
}

#[derive(Debug, PartialEq)]
pub enum KeepAwake {
    Absent,
    Active,
    /// Older than the limit: a forgotten flag, ignored until touched again.
    Stale,
}

/// The keep-awake file by its age (None = no file); `max` 0 = never expires.
pub fn keep_awake(age: Option<u64>, max: u64) -> KeepAwake {
    match age {
        None => KeepAwake::Absent,
        Some(a) if max > 0 && a > max => KeepAwake::Stale,
        Some(_) => KeepAwake::Active,
    }
}

/// Last time each reason was busy: now for the busy ones, else the stored `last_<reason>`. In REASONS order, only reasons seen at least once.
pub fn last_seen(b: &Busy, state: &std::collections::HashMap<String, u64>, now: u64) -> Vec<(&'static str, u64)> {
    REASONS
        .iter()
        .zip(b.flags)
        .filter_map(|(r, f)| if f { Some((*r, now)) } else { state.get(&format!("last_{r}")).map(|t| (*r, *t)) })
        .collect()
}

pub fn textfile_last_seen(l: &[(&str, u64)]) -> String {
    let mut o = vec![
        "# HELP ai_idle_last_busy_timestamp_seconds Last check that found this reason busy (shows what reset the idle time between Prometheus pulls).".to_string(),
        "# TYPE ai_idle_last_busy_timestamp_seconds gauge".to_string(),
    ];
    for (r, t) in l {
        o.push(format!("ai_idle_last_busy_timestamp_seconds{{reason=\"{r}\"}} {t}"));
    }
    o.join("\n") + "\n"
}

/// Running containers that are not the always-on stack (benchmarks, sandboxes, proxies of a run).
pub fn extra_containers(names: &str, base: &[&str]) -> Vec<String> {
    names.lines().map(str::trim).filter(|n| !n.is_empty() && !base.contains(n)).map(str::to_string).collect()
}

/// (id, status) of every model in the llama router's `/v1/models` answer.
pub fn models(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("\"id\"") {
        rest = &rest[i + 4..];
        let Some(id) = string_value(rest) else { continue };
        let end = rest.find("\"id\"").unwrap_or(rest.len());
        let chunk = &rest[..end];
        let status = chunk.find("\"value\"").and_then(|j| string_value(&chunk[j + 7..])).unwrap_or_default();
        out.push((id, status));
    }
    out
}

/// `: "text"` at the start of `s` (after the key).
fn string_value(s: &str) -> Option<String> {
    let s = s.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(s[..s.find('"')?].to_string())
}

/// From a model's Prometheus `/metrics`: (requests in flight or queued, tokens processed so far).
pub fn llama_metrics(text: &str) -> Option<(f64, f64)> {
    let mut active = None;
    let mut count = 0.0;
    let mut seen_count = false;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(k), Some(v)) = (it.next(), it.next()) else { continue };
        let Ok(v) = v.parse::<f64>() else { continue };
        match k {
            "llamacpp:requests_processing" | "llamacpp:requests_deferred" => *active.get_or_insert(0.0) += v,
            "llamacpp:prompt_tokens_total" | "llamacpp:tokens_predicted_total" => {
                count += v;
                seen_count = true;
            }
            _ => {}
        }
    }
    Some((active?, if seen_count { count } else { return None }))
}

/// From the ai-status service's `/activity`: is a tab open, i.e. was `/ai-status` polled within `within` seconds (an open, visible tab polls every 5 s)? None = not readable.
pub fn tab_open(body: &str, within: u64) -> Option<bool> {
    let rest = body[body.find("\"last_poll_age_s\"")? + 17..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("null") {
        return Some(false);
    }
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    Some(rest[..end].parse::<u64>().ok()? <= within)
}

/// The decision: idle for `limit` seconds since the last busy check (or the boot) means power off.
pub fn decide(now: u64, last_busy: u64, limit: u64) -> (u64, bool) {
    let idle = now.saturating_sub(last_busy);
    (idle, idle >= limit)
}

pub fn textfile(b: &Busy, idle: u64, limit: u64, dry_run: bool, boot: u64, now: u64, keep_stale: bool) -> String {
    let mut o = vec![
        "# HELP ai_idle_busy What keeps ai-server awake (1 = busy for this reason).".to_string(),
        "# TYPE ai_idle_busy gauge".to_string(),
    ];
    for (r, f) in REASONS.iter().zip(b.flags) {
        o.push(format!("ai_idle_busy{{reason=\"{r}\"}} {}", u8::from(f)));
    }
    o.push("# HELP ai_idle_idle_seconds Seconds since the last busy check (or the boot).".into());
    o.push("# TYPE ai_idle_idle_seconds gauge".into());
    o.push(format!("ai_idle_idle_seconds {idle}"));
    o.push("# HELP ai_idle_limit_seconds Idle time after which ai-server powers off.".into());
    o.push("# TYPE ai_idle_limit_seconds gauge".into());
    o.push(format!("ai_idle_limit_seconds {limit}"));
    o.push("# HELP ai_idle_dry_run 1 = logs only, never powers off.".into());
    o.push("# TYPE ai_idle_dry_run gauge".into());
    o.push(format!("ai_idle_dry_run {}", u8::from(dry_run)));
    o.push("# HELP ai_idle_keep_awake_stale 1 = the keep-awake file is older than KEEP_AWAKE_MAX_HOURS and ignored.".into());
    o.push("# TYPE ai_idle_keep_awake_stale gauge".into());
    o.push(format!("ai_idle_keep_awake_stale {}", u8::from(keep_stale)));
    o.push("# HELP ai_boot_time_seconds Boot time of ai-server (btime).".into());
    o.push("# TYPE ai_boot_time_seconds gauge".into());
    o.push(format!("ai_boot_time_seconds {boot}"));
    o.push("# HELP ai_idle_updated_timestamp_seconds Time of this check.".into());
    o.push("# TYPE ai_idle_updated_timestamp_seconds gauge".into());
    o.push(format!("ai_idle_updated_timestamp_seconds {now}"));
    o.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_counts_pty_logins_and_lasting_commands() {
        let c: Vec<(u64, String)> = [
            (500, "sshd: /usr/sbin/sshd -D [listener] 0 of 10-100 startups"),
            (30, "sshd-session: ai [priv]"),
            (2, "sshd-session: ai@notty"),
            (30, "sshd-session: ai-ops@notty"),
            (10, "sshd-session: ai@notty"),
            (1, "sshd-session: ai@pts/0\0"),
            (900, "sshd: bob@pts/3"),
            (900, "bash"),
        ]
        .iter()
        .map(|(a, s)| (*a, s.to_string()))
        .collect();
        assert_eq!(ssh_sessions(&c, 10), 4);
        assert_eq!(ssh_sessions(&c, 60), 2);
    }

    #[test]
    fn process_age_from_proc_stat() {
        let stat = "4242 (sshd-session) S 1 4242 4242 0 -1 4194560 600 0 0 0 1 2 0 0 20 0 1 0 12000 9000000 1500 18446744073709551615";
        assert_eq!(process_age(stat, 150.5), Some(30));
        assert_eq!(process_age("1 (a b) S 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 99999", 1.0), Some(0));
        assert_eq!(process_age("garbage", 10.0), None);
    }

    #[test]
    fn keep_awake_expires() {
        assert_eq!(keep_awake(None, 12 * 3600), KeepAwake::Absent);
        assert_eq!(keep_awake(Some(3600), 12 * 3600), KeepAwake::Active);
        assert_eq!(keep_awake(Some(12 * 3600), 12 * 3600), KeepAwake::Active);
        assert_eq!(keep_awake(Some(12 * 3600 + 1), 12 * 3600), KeepAwake::Stale);
        assert_eq!(keep_awake(Some(99 * 3600), 0), KeepAwake::Active);
    }

    #[test]
    fn last_busy_per_reason_carries_over() {
        let mut b = Busy::default();
        b.set("llama", "tokens");
        let prev = [("last_webui".to_string(), 900u64), ("last_llama".to_string(), 800)].into_iter().collect();
        let l = last_seen(&b, &prev, 1000);
        assert_eq!(l, vec![("llama", 1000), ("webui", 900)]);
        let t = textfile_last_seen(&l);
        assert!(t.contains("ai_idle_last_busy_timestamp_seconds{reason=\"llama\"} 1000\n"));
        assert!(t.contains("ai_idle_last_busy_timestamp_seconds{reason=\"webui\"} 900\n"));
        assert!(!t.contains("reason=\"ssh\""));
    }

    #[test]
    fn extra_containers_skip_the_stack() {
        let n = "open-webui\nllama-server\nreplay-run-1\n\naider-proxy\n";
        assert_eq!(extra_containers(n, &["llama-server", "open-webui"]), vec!["replay-run-1", "aider-proxy"]);
        assert!(extra_containers("open-webui\nllama-server\n", &["llama-server", "open-webui"]).is_empty());
    }

    #[test]
    fn models_from_router() {
        let b = r#"{"data":[{"id":"qwen4-35b-a3b","aliases":[],"status":{"value":"loaded","args":["--port","53475"]}},{"id" : "unc","status":{"value":"unloaded"}}]}"#;
        assert_eq!(models(b), vec![("qwen4-35b-a3b".to_string(), "loaded".to_string()), ("unc".to_string(), "unloaded".to_string())]);
        assert!(models("{}").is_empty());
    }

    #[test]
    fn metrics_active_and_tokens() {
        let t = "# HELP x\nllamacpp:prompt_tokens_total 794580\nllamacpp:tokens_predicted_total 375908\nllamacpp:requests_processing 1\nllamacpp:requests_deferred 0\n";
        assert_eq!(llama_metrics(t), Some((1.0, 1_170_488.0)));
        assert_eq!(llama_metrics("llamacpp:requests_processing 0\nllamacpp:prompt_tokens_total 1e3\nllamacpp:tokens_predicted_total 0"), Some((0.0, 1000.0)));
        assert_eq!(llama_metrics("garbage"), None);
    }

    #[test]
    fn tab_open_from_the_status_activity() {
        let body = r#"{"status_polls":42,"last_poll_age_s":4}"#;
        assert_eq!(tab_open(body, 90), Some(true));
        assert_eq!(tab_open(r#"{"status_polls":42,"last_poll_age_s":90}"#, 90), Some(true));
        assert_eq!(tab_open(r#"{"status_polls":42,"last_poll_age_s":91}"#, 90), Some(false));
        assert_eq!(tab_open(r#"{"status_polls":0,"last_poll_age_s":null}"#, 90), Some(false));
        assert_eq!(tab_open("not json", 90), None);
        assert_eq!(tab_open("", 90), None);
    }

    #[test]
    fn decide_after_the_limit() {
        assert_eq!(decide(1000, 900, 1800), (100, false));
        assert_eq!(decide(2700, 900, 1800), (1800, true));
        assert_eq!(decide(10, 900, 1800), (0, false));
    }

    #[test]
    fn busy_names_and_textfile() {
        let mut b = Busy::default();
        b.set("inhibit", "keep-awake file");
        b.set("containers", "replay-run-1");
        assert!(b.any());
        assert_eq!(b.names(), vec!["inhibit", "containers"]);
        let t = textfile(&b, 60, 1800, true, 1797, 2000, true);
        assert!(t.contains("ai_idle_keep_awake_stale 1\n"));
        assert!(t.contains("ai_idle_busy{reason=\"inhibit\"} 1\n"));
        assert!(t.contains("ai_idle_busy{reason=\"ssh\"} 0\n"));
        assert!(t.contains("ai_idle_dry_run 1\n"));
        assert!(t.contains("ai_boot_time_seconds 1797\n"));
        assert!(t.contains("ai_idle_updated_timestamp_seconds 2000\n"));
        assert!(!Busy::default().any());
    }
}
