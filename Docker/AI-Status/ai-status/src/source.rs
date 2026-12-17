//! Parsers for what the service reads: llama.cpp router `/models`, `/slots`, `/metrics`, dcgm-exporter `/metrics`, `/proc/meminfo`, `/proc/stat`.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ModelState {
    pub id: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slot {
    pub processing: bool,
    pub prompt_left: u64,
    pub gen_left: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metrics {
    pub read_tokens: f64,
    pub read_secs: f64,
    pub write_tokens: f64,
    pub write_secs: f64,
    pub processing: u32,
    pub deferred: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gpu {
    pub load_pct: f64,
    pub vram_used_mib: f64,
    pub vram_total_mib: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mem {
    /// Memory held by programs: total - free - page cache.
    pub programs_gib: f64,
    /// Page cache (files kept in RAM: Buffers + Cached + SReclaimable - Shmem); here mostly the model files.
    pub cache_gib: f64,
    pub free_gib: f64,
    pub total_gib: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuSample {
    pub busy: u64,
    pub total: u64,
}

pub fn parse_models(body: &str) -> Option<Vec<ModelState>> {
    let v: Value = serde_json::from_str(body).ok()?;
    let list = v.get("data")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?.to_string();
                let status = m.pointer("/status/value").and_then(Value::as_str).unwrap_or("unknown").to_string();
                Some(ModelState { id, status })
            })
            .collect(),
    )
}

fn num(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// Only counters are taken from a slot; its params, task id and any text stay behind.
pub fn parse_slots(body: &str) -> Option<Vec<Slot>> {
    let v: Value = serde_json::from_str(body).ok()?;
    Some(
        v.as_array()?
            .iter()
            .map(|s| {
                let processing = s.get("is_processing").and_then(Value::as_bool).unwrap_or(false);
                if !processing {
                    return Slot::default();
                }
                let prompt_left = num(s, "n_prompt_tokens").saturating_sub(num(s, "n_prompt_tokens_cache")).saturating_sub(num(s, "n_prompt_tokens_processed"));
                let gen_left = s.pointer("/next_token/0/n_remain").and_then(Value::as_u64).unwrap_or(0);
                Slot { processing, prompt_left, gen_left }
            })
            .collect(),
    )
}

fn sample(text: &str, name: &str) -> Option<f64> {
    text.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
        let (key, value) = l.rsplit_once(' ')?;
        let key = key.split('{').next()?.trim();
        (key == name).then(|| value.trim().parse().ok()).flatten()
    })
}

pub fn parse_metrics(text: &str) -> Metrics {
    let f = |n: &str| sample(text, n).unwrap_or(0.0);
    Metrics {
        read_tokens: f("llamacpp:prompt_tokens_total"),
        read_secs: f("llamacpp:prompt_seconds_total"),
        write_tokens: f("llamacpp:tokens_predicted_total"),
        write_secs: f("llamacpp:tokens_predicted_seconds_total"),
        processing: f("llamacpp:requests_processing") as u32,
        deferred: f("llamacpp:requests_deferred") as u32,
    }
}

pub fn parse_dcgm(text: &str) -> Option<Gpu> {
    let used = sample(text, "DCGM_FI_DEV_FB_USED")?;
    let free = sample(text, "DCGM_FI_DEV_FB_FREE")?;
    Some(Gpu { load_pct: sample(text, "DCGM_FI_DEV_GPU_UTIL")?, vram_used_mib: used, vram_total_mib: used + free })
}

pub fn parse_meminfo(text: &str) -> Option<Mem> {
    let kb = |name: &str| {
        text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
    };
    let total = kb("MemTotal")?;
    let free = kb("MemFree")?;
    let cache = (kb("Buffers").unwrap_or(0.0) + kb("Cached").unwrap_or(0.0) + kb("SReclaimable").unwrap_or(0.0) - kb("Shmem").unwrap_or(0.0)).max(0.0);
    let programs = (total - free - cache).max(0.0);
    let gib = 1024.0 * 1024.0;
    Some(Mem { programs_gib: programs / gib, cache_gib: cache / gib, free_gib: free / gib, total_gib: total / gib })
}

/// First `cpu` line of /proc/stat: user nice system idle iowait irq softirq steal; idle and iowait count as not busy.
pub fn parse_cpu(stat: &str) -> Option<CpuSample> {
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    let f: Vec<u64> = line.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
    if f.len() < 8 {
        return None;
    }
    let total: u64 = f.iter().sum();
    Some(CpuSample { busy: total - f[3] - f[4], total })
}

pub fn cpu_pct(old: CpuSample, new: CpuSample) -> Option<f64> {
    let total = new.total.checked_sub(old.total).filter(|t| *t > 0)?;
    let busy = new.busy.saturating_sub(old.busy);
    Some(busy as f64 * 100.0 / total as f64)
}

/// Logical CPUs: the `cpuN` lines of /proc/stat.
pub fn parse_logical_cpus(stat: &str) -> Option<u32> {
    let n = stat.lines().filter(|l| l.strip_prefix("cpu").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))).count();
    (n > 0).then_some(n as u32)
}

/// Physical cores: distinct (physical id, core id) pairs of /proc/cpuinfo; hyper-threads share a pair.
pub fn parse_physical_cores(cpuinfo: &str) -> Option<u32> {
    let mut cores = std::collections::HashSet::new();
    let (mut package, mut core) = (None, None);
    let mut flush = |package: &mut Option<String>, core: &mut Option<String>| {
        if let Some(c) = core.take() {
            cores.insert((package.take().unwrap_or_default(), c));
        }
        *package = None;
    };
    for l in cpuinfo.lines() {
        match l.split_once(':') {
            Some((k, v)) if k.trim() == "physical id" => package = Some(v.trim().to_string()),
            Some((k, v)) if k.trim() == "core id" => core = Some(v.trim().to_string()),
            None if l.trim().is_empty() => flush(&mut package, &mut core),
            _ => {}
        }
    }
    flush(&mut package, &mut core);
    (!cores.is_empty()).then_some(cores.len() as u32)
}

/// Busy share of all logical CPUs -> share of the physical cores (busy logical CPUs / cores), capped at 100.
pub fn core_pct(logical_pct: f64, logical: u32, cores: u32) -> f64 {
    (logical_pct * logical as f64 / cores.max(1) as f64).min(100.0)
}

/// Docker/Llama-Queue `/queue/status`: requests now wait there, not in llama.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct QueueCounts {
    pub running: u32,
    pub waiting: u32,
    /// The GPU belongs to ComfyUI: an image is being made (the queue's image gate).
    pub image: bool,
}

pub fn parse_queue(body: &str) -> Option<QueueCounts> {
    let v: Value = serde_json::from_str(body).ok()?;
    Some(QueueCounts { running: v.get("running")?.as_u64()? as u32, waiting: v.get("waiting")?.as_u64()? as u32, image: v.get("image").and_then(Value::as_bool).unwrap_or(false) })
}

/// Docker/Llama-Queue `/queue/mine`: the viewer's own place, nothing else is taken over.
#[derive(Debug, PartialEq, Clone, serde::Serialize)]
pub struct Mine {
    pub position: u32,
    pub running: u32,
    pub wait_s: u64,
}

pub fn parse_mine(body: &str) -> Option<Mine> {
    let v: Value = serde_json::from_str(body).ok()?;
    Some(Mine { position: v.get("position")?.as_u64()? as u32, running: v.get("running")?.as_u64()? as u32, wait_s: v.get("wait_s")?.as_u64()? })
}
