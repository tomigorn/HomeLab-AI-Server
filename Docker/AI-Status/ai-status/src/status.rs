//! The status every user sees: counts, model, rough wait and machine load. Built only from numbers; nothing about who asked or what.

use crate::source::{Gpu, Mem, Metrics, Mine, ModelState, QueueCounts, Slot};
use serde::Serialize;

pub struct Loaded {
    pub id: String,
    pub slots: Vec<Slot>,
    pub metrics: Metrics,
}

pub struct Inputs {
    /// `None`: the router did not answer.
    pub models: Option<Vec<ModelState>>,
    pub loaded: Vec<Loaded>,
    pub gpu: Option<Gpu>,
    pub cpu_pct: Option<f64>,
    pub cpu_cores: Option<u32>,
    pub mem: Option<Mem>,
    pub benchmark_flag: bool,
    /// Docker/Llama-Queue counts; `None` = queue not answering, llama's own counters are used.
    pub queue: Option<QueueCounts>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GpuOut {
    pub load_pct: f64,
    pub vram_used_gib: f64,
    pub vram_total_gib: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RamOut {
    pub programs_gib: f64,
    pub cache_gib: f64,
    pub free_gib: f64,
    pub total_gib: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Speed {
    pub read_tok_s: f64,
    pub write_tok_s: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Status {
    pub state: &'static str,
    pub running: u32,
    pub waiting: u32,
    pub wait_s: u64,
    pub model: Option<String>,
    pub model_id: Option<String>,
    pub switching_to: Option<String>,
    pub work: Option<&'static str>,
    pub benchmark_series: bool,
    pub gpu: Option<GpuOut>,
    pub cpu_pct: Option<f64>,
    pub cpu_cores: Option<u32>,
    pub ram: Option<RamOut>,
    pub speed: Option<Speed>,
    pub updated: u64,
    /// Only the viewer's own place in the queue, added per request (never cached or shared).
    pub mine: Option<Mine>,
}

/// Models offered in Open WebUI and their short names; any other model is only reachable through the coding API.
const CHAT_MODELS: [(&str, &str); 2] = [("qwen4-35b-a3b", "main"), ("qwen4-35b-a3b-uncensored", "Uncensored")];

/// Fallback speeds (README Tuning) until a model has finished its first request.
const DEFAULT_READ_TOK_S: f64 = 800.0;
const DEFAULT_WRITE_TOK_S: f64 = 30.0;
/// A typical chat answer and prompt, for requests whose length is not known yet.
const TYPICAL_ANSWER_TOKENS: f64 = 600.0;
const TYPICAL_PROMPT_TOKENS: f64 = 3000.0;
/// Model switch from the page cache takes ~7 s, after a boot longer.
const SWITCH_SECS: f64 = 20.0;

pub fn label(id: &str) -> String {
    CHAT_MODELS.iter().find(|(m, _)| *m == id).map(|(_, l)| l.to_string()).unwrap_or_else(|| id.to_string())
}

fn rate(tokens: f64, secs: f64, default: f64) -> f64 {
    if tokens > 0.0 && secs > 0.0 { tokens / secs } else { default }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Rough wait for a new request: what the running requests still have to read plus a typical answer, a typical request per waiting one, and a model switch.
fn wait_secs(loaded: &[Loaded], queued: Option<u32>, switching: bool) -> f64 {
    let mut secs = 0.0;
    for (n, l) in loaded.iter().enumerate() {
        let read = rate(l.metrics.read_tokens, l.metrics.read_secs, DEFAULT_READ_TOK_S);
        let write = rate(l.metrics.write_tokens, l.metrics.write_secs, DEFAULT_WRITE_TOK_S);
        for s in l.slots.iter().filter(|s| s.processing) {
            secs += s.prompt_left as f64 / read + (s.gen_left as f64).min(TYPICAL_ANSWER_TOKENS) / write;
        }
        let waiting = match queued {
            Some(q) if n == 0 => q,
            Some(_) => 0,
            None => l.metrics.deferred,
        };
        secs += waiting as f64 * (TYPICAL_PROMPT_TOKENS / read + TYPICAL_ANSWER_TOKENS / write);
    }
    if switching {
        secs += SWITCH_SECS;
    }
    secs
}

pub fn build(i: &Inputs, now: u64) -> Status {
    let gpu = i.gpu.as_ref().map(|g| GpuOut {
        load_pct: round1(g.load_pct),
        vram_used_gib: round1(g.vram_used_mib / 1024.0),
        vram_total_gib: round1(g.vram_total_mib / 1024.0),
    });
    let ram = i.mem.as_ref().map(|m| RamOut { programs_gib: round1(m.programs_gib), cache_gib: round1(m.cache_gib), free_gib: round1(m.free_gib), total_gib: round1(m.total_gib) });
    let cpu_pct = i.cpu_pct.map(round1);
    let Some(models) = &i.models else {
        return Status {
            state: "offline",
            running: 0,
            waiting: 0,
            wait_s: 0,
            model: None,
            model_id: None,
            switching_to: None,
            work: None,
            benchmark_series: i.benchmark_flag,
            gpu,
            cpu_pct,
            cpu_cores: i.cpu_cores,
            ram,
            speed: None,
            updated: now,
            mine: None,
        };
    };
    let loading = models.iter().find(|m| m.status == "loading");
    let switching = loading.is_some();
    let running: u32 = i.loaded.iter().map(|l| l.metrics.processing.max(l.slots.iter().filter(|s| s.processing).count() as u32)).sum();
    let waiting: u32 = i.queue.map(|q| q.waiting).unwrap_or_else(|| i.loaded.iter().map(|l| l.metrics.deferred).sum());
    let busy = running + waiting > 0;
    let current = i.loaded.first();
    let image = i.queue.is_some_and(|q| q.image);
    let state = match (i.benchmark_flag && (busy || switching || image), switching, busy) {
        (true, _, _) => "benchmark",
        _ if image => "image",
        (_, true, _) => "switching",
        (_, _, true) => "busy",
        _ => "free",
    };
    let work = match state {
        "benchmark" => Some("benchmark"),
        "image" => Some("image"),
        "busy" => Some(match current {
            Some(l) if CHAT_MODELS.iter().any(|(m, _)| *m == l.id) => "chat or coding API",
            _ => "coding API",
        }),
        _ => None,
    };
    let speed = current.map(|l| Speed {
        read_tok_s: round1(rate(l.metrics.read_tokens, l.metrics.read_secs, DEFAULT_READ_TOK_S)),
        write_tok_s: round1(rate(l.metrics.write_tokens, l.metrics.write_secs, DEFAULT_WRITE_TOK_S)),
    });
    Status {
        state,
        running,
        waiting,
        wait_s: wait_secs(&i.loaded, i.queue.map(|q| q.waiting), switching).round() as u64,
        model: current.map(|l| label(&l.id)),
        model_id: current.map(|l| l.id.clone()),
        switching_to: loading.map(|m| label(&m.id)),
        work,
        benchmark_series: i.benchmark_flag,
        gpu,
        cpu_pct,
        cpu_cores: i.cpu_cores,
        ram,
        speed,
        updated: now,
        mine: None,
    }
}
