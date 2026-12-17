use ai_status::source::*;
use ai_status::status::*;

const MODELS_LOADED: &str = include_str!("fixtures/models-loaded.json");
const MODELS_MAIN: &str = include_str!("fixtures/models-main.json");
const MODELS_SWITCHING: &str = include_str!("fixtures/models-switching.json");
const SLOTS_IDLE: &str = include_str!("fixtures/slots-idle.json");
const SLOTS_BUSY: &str = include_str!("fixtures/slots-busy.json");
const METRICS_BUSY: &str = include_str!("fixtures/metrics-busy.txt");
const METRICS_IDLE: &str = include_str!("fixtures/metrics-idle.txt");
const DCGM: &str = include_str!("fixtures/dcgm.txt");
const MEMINFO: &str = include_str!("fixtures/meminfo.txt");
const STAT_40: &str = include_str!("fixtures/stat-40.txt");
const CPUINFO_20C: &str = include_str!("fixtures/cpuinfo-20c-40t.txt");

fn inputs(models: &str, id: &str, slots: &str, metrics: &str, flag: bool) -> Inputs {
    Inputs {
        models: parse_models(models),
        loaded: vec![Loaded { id: id.into(), slots: parse_slots(slots).unwrap(), metrics: parse_metrics(metrics) }],
        gpu: parse_dcgm(DCGM),
        cpu_pct: Some(12.5),
        cpu_cores: Some(20),
        mem: parse_meminfo(MEMINFO),
        benchmark_flag: flag,
        queue: None,
    }
}

fn idle() -> Inputs {
    inputs(MODELS_MAIN, "qwen4-35b-a3b", SLOTS_IDLE, METRICS_IDLE, false)
}

fn one_running() -> Inputs {
    inputs(MODELS_MAIN, "qwen4-35b-a3b", SLOTS_BUSY, METRICS_BUSY, false)
}

fn one_waiting() -> Inputs {
    inputs(MODELS_MAIN, "qwen4-35b-a3b", SLOTS_BUSY, &METRICS_BUSY.replace("requests_deferred 0", "requests_deferred 1"), false)
}

#[test]
fn parses_router_models() {
    let m = parse_models(MODELS_SWITCHING).unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(m[1], ModelState { id: "qwen4-35b-a3b".into(), status: "loaded".into() });
    assert_eq!(m[2].status, "loading");
    assert!(parse_models("not json").is_none());
}

#[test]
fn parses_slots_into_numbers_only() {
    assert_eq!(parse_slots(SLOTS_IDLE).unwrap(), vec![Slot { processing: false, prompt_left: 0, gen_left: 0 }]);
    assert_eq!(parse_slots(SLOTS_BUSY).unwrap(), vec![Slot { processing: true, prompt_left: 18453 - 3776, gen_left: 1707 }]);
}

#[test]
fn parses_llama_metrics() {
    let m = parse_metrics(METRICS_BUSY);
    assert_eq!((m.read_tokens, m.read_secs, m.write_tokens, m.write_secs), (6131.0, 30.1516, 174.0, 14.5442));
    assert_eq!((m.processing, m.deferred), (1, 0));
}

#[test]
fn parses_gpu_and_memory() {
    assert_eq!(parse_dcgm(DCGM).unwrap(), Gpu { load_pct: 31.0, vram_used_mib: 11245.0, vram_total_mib: 12030.0 });
    assert!(parse_dcgm("").is_none());
    let m = parse_meminfo(MEMINFO).unwrap();
    assert!((m.total_gib - 247.0).abs() < 0.1, "{m:?}");
    // cache = Buffers + Cached + SReclaimable - Shmem = 244.6 M kB; programs = total - free - cache
    assert!((m.cache_gib - 233.26).abs() < 0.01, "{m:?}");
    assert!((m.programs_gib - 10.87).abs() < 0.01, "{m:?}");
    assert!((m.free_gib - 2.86).abs() < 0.01, "{m:?}");
    assert!((m.programs_gib + m.cache_gib + m.free_gib - m.total_gib).abs() < 0.001, "{m:?}");
    assert!(parse_meminfo("MemTotal: 1 kB\nMemFree: 1 kB\n").is_some(), "old kernels without Shmem/SReclaimable still parse");
}

#[test]
fn cpu_percent_from_two_samples() {
    let a = parse_cpu("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n").unwrap();
    assert_eq!(a, CpuSample { busy: 150, total: 1000 });
    let b = parse_cpu("cpu  200 0 100 1100 100 0 0 0 0 0\n").unwrap();
    assert_eq!(cpu_pct(a, b), Some(30.0));
    assert_eq!(cpu_pct(a, a), None);
}

#[test]
fn idle_is_free() {
    let s = build(&idle(), 1);
    assert_eq!((s.state, s.running, s.waiting, s.wait_s, s.work), ("free", 0, 0, 0, None));
    assert_eq!(s.model.as_deref(), Some("main"));
    assert_eq!(s.model_id.as_deref(), Some("qwen4-35b-a3b"));
}

#[test]
fn one_request_is_busy_one_running() {
    let s = build(&one_running(), 1);
    assert_eq!((s.state, s.running, s.waiting), ("busy", 1, 0));
    assert_eq!(s.work, Some("chat or coding API"));
    // 14,677 prompt tokens left at 203 tok/s + 600 typical answer tokens at 12 tok/s
    assert_eq!(s.wait_s, 122);
}

#[test]
fn second_request_is_one_waiting() {
    let s = build(&one_waiting(), 1);
    assert_eq!((s.state, s.running, s.waiting), ("busy", 1, 1));
    // + one typical request: 3,000 prompt tokens and 600 answer tokens at the measured speeds
    assert_eq!(s.wait_s, 187);
}

#[test]
fn benchmark_flag_with_work_is_red() {
    let s = build(&inputs(MODELS_LOADED, "laguna-s-2.1", SLOTS_BUSY, METRICS_BUSY, true), 1);
    assert_eq!((s.state, s.work, s.benchmark_series), ("benchmark", Some("benchmark"), true));
    assert_eq!(s.model.as_deref(), Some("laguna-s-2.1"));
}

#[test]
fn benchmark_flag_without_work_stays_free() {
    let s = build(&inputs(MODELS_MAIN, "qwen4-35b-a3b", SLOTS_IDLE, METRICS_IDLE, true), 1);
    assert_eq!((s.state, s.benchmark_series), ("free", true));
}

#[test]
fn model_only_for_coding_is_coding_api() {
    let s = build(&inputs(MODELS_LOADED, "laguna-s-2.1", SLOTS_BUSY, METRICS_BUSY, false), 1);
    assert_eq!(s.work, Some("coding API"));
}

#[test]
fn loading_model_is_switching() {
    let s = build(&inputs(MODELS_SWITCHING, "qwen4-35b-a3b", SLOTS_IDLE, METRICS_IDLE, false), 1);
    assert_eq!(s.state, "switching");
    assert_eq!(s.switching_to.as_deref(), Some("Uncensored"));
    assert_eq!(s.wait_s, 20);
}

#[test]
fn router_down_is_offline() {
    let i = Inputs { models: None, loaded: vec![], gpu: None, cpu_pct: None, cpu_cores: None, mem: None, benchmark_flag: false, queue: None };
    let s = build(&i, 1);
    assert_eq!(s.state, "offline");
}

#[test]
fn counts_logical_cpus_and_physical_cores() {
    assert_eq!(parse_logical_cpus(STAT_40), Some(40));
    assert_eq!(parse_physical_cores(CPUINFO_20C), Some(20));
    assert_eq!(parse_physical_cores("processor\t: 0\nmodel name\t: x\n"), None, "no core ids: unknown, not guessed");
    let two_sockets = "physical id\t: 0\ncore id\t: 0\n\nphysical id\t: 1\ncore id\t: 0\n\nphysical id\t: 0\ncore id\t: 0\n";
    assert_eq!(parse_physical_cores(two_sockets), Some(2), "same core id on another socket is another core");
}

#[test]
fn cpu_is_relative_to_physical_cores() {
    let cpu = parse_cpu(STAT_40).unwrap();
    assert_eq!(cpu, CpuSample { busy: 5000, total: 10000 });
    // 49 % of 40 logical CPUs busy = 19.6 busy CPUs = 98 % of 20 cores
    assert_eq!(core_pct(49.0, 40, 20), 98.0);
    assert_eq!(core_pct(60.0, 40, 20), 100.0, "capped at 100");
    assert_eq!(core_pct(12.5, 20, 20), 12.5, "no hyper-threads: unchanged");
}

#[test]
fn machine_values_are_rounded_gib_and_percent() {
    let s = build(&idle(), 1);
    let g = s.gpu.unwrap();
    assert_eq!((g.load_pct, g.vram_used_gib, g.vram_total_gib), (31.0, 11.0, 11.7));
    let r = s.ram.unwrap();
    assert_eq!((r.programs_gib, r.cache_gib, r.free_gib, r.total_gib), (10.9, 233.3, 2.9, 247.0));
    assert_eq!(s.cpu_pct, Some(12.5));
    assert_eq!(s.cpu_cores, Some(20));
}

#[test]
fn labels() {
    assert_eq!(label("qwen4-35b-a3b"), "main");
    assert_eq!(label("qwen4-35b-a3b-uncensored"), "Uncensored");
    assert_eq!(label("laguna-s-2.1"), "laguna-s-2.1");
}

fn keys(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                out.push(k.clone());
                keys(x, out);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| keys(x, out)),
        _ => {}
    }
}

// Spec item 3: the slots fixture carries a prompt, an answer, a user and chat/conversation ids; none of it may reach the status.
#[test]
fn status_holds_no_user_chat_or_text() {
    for (i, mine) in [
        (idle(), None),
        (one_running(), None),
        (one_waiting(), None),
        (inputs(MODELS_LOADED, "laguna-s-2.1", SLOTS_BUSY, METRICS_BUSY, true), None),
        (queued(2), parse_mine(r#"{"position":2,"running":1,"wait_s":61}"#)),
    ] {
        let mut st = build(&i, 1);
        st.mine = mine;
        let json = serde_json::to_string(&st).unwrap();
        for secret in ["SECRET", "diary", "alice", "c0ffee", "conv-5678", "<think>", "177"] {
            assert!(!json.contains(secret), "{secret} leaked: {json}");
        }
        let mut k = vec![];
        keys(&serde_json::from_str(&json).unwrap(), &mut k);
        for key in &k {
            for bad in ["user", "chat", "prompt", "content", "conversation", "task", "text", "message", "name"] {
                assert!(!key.contains(bad), "field {key} in {json}");
            }
        }
        let allowed = [
            "state", "running", "waiting", "wait_s", "model", "model_id", "switching_to", "work", "benchmark_series", "gpu", "load_pct",
            "vram_used_gib", "vram_total_gib", "cpu_pct", "cpu_cores", "ram", "programs_gib", "cache_gib", "free_gib", "total_gib", "speed", "read_tok_s", "write_tok_s", "updated", "mine", "position",
        ];
        for key in &k {
            assert!(allowed.contains(&key.as_str()), "unexpected field {key}");
        }
    }
}

fn queued(waiting: u32) -> Inputs {
    let mut i = one_running();
    i.queue = parse_queue(&format!(r#"{{"running":3,"waiting":{waiting},"model":"qwen4-35b-a3b"}}"#));
    i
}

// Fair queue (spec docs/specs/fair-queue.md): requests wait in the queue, not in llama, so "waiting" comes from the queue.
#[test]
fn waiting_comes_from_the_queue() {
    assert_eq!(parse_queue(r#"{"running":3,"waiting":2,"model":"x"}"#), Some(QueueCounts { running: 3, waiting: 2, image: false }));
    assert_eq!(parse_queue("nope"), None);
    let s = build(&queued(2), 1);
    assert_eq!((s.state, s.waiting), ("busy", 2));
    // one running (122 s, as above) + two typical requests (65 s each)
    assert_eq!(s.wait_s, 252);
    let idle_llama_but_queued = Inputs { queue: parse_queue(r#"{"running":0,"waiting":1,"model":null}"#), ..idle() };
    assert_eq!(build(&idle_llama_but_queued, 1).state, "busy");
}

#[test]
fn mine_is_parsed_to_three_numbers() {
    assert_eq!(parse_mine(r#"{"position":2,"running":0,"wait_s":61,"extra":"x"}"#), Some(Mine { position: 2, running: 0, wait_s: 61 }));
    assert_eq!(parse_mine("{}"), None);
    let s = build(&idle(), 1);
    assert_eq!(s.mine, None, "nobody's own data unless the caller adds the viewer's");
}

#[test]
fn image_being_made_is_its_own_state() {
    assert_eq!(parse_queue(r#"{"running":1,"waiting":0,"model":"image","image":true}"#), Some(QueueCounts { running: 1, waiting: 0, image: true }));
    assert_eq!(parse_queue(r#"{"running":1,"waiting":0,"model":"x"}"#).map(|q| q.image), Some(false));
    let making = Inputs { queue: parse_queue(r#"{"running":1,"waiting":2,"model":"image","image":true}"#), ..idle() };
    let s = build(&making, 1);
    assert_eq!((s.state, s.work, s.waiting), ("image", Some("image"), 2));
    let bench = Inputs { benchmark_flag: true, ..making };
    assert_eq!(build(&bench, 1).state, "benchmark");
}
