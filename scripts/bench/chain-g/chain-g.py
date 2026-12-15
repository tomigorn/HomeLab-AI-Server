# Chain G: tuning round after chain F: more speed at equal quality (ctx per slot + lowest n-cpu-moe, MTP draft length, mlock), quality guard per variant.
# Usage: chain-g.py <phase> --out DIR [--ini models.ini.before-g] [--label L]
#   check   : dry check (no GPU, no request to llama): ini, variant flags, prompts, images, ports, sample models.ini.g + compose/.env edits as diffs
#   probe   : speed probe through the router (--label): 1 warm-up, 3 x 4.5k-token code prompt (prompt tok/s), 3 x thinking prompt (gen tok/s, MTP acceptance)
#   quality : HumanEval+ first 20 problems through the router (--label): greedy, thinking on, same as the full run of 2026-12-14
#   pause   : two-user repro (--label): main streams a ~2000-token answer, 5 s later a request on uncensored; exit 0 = the first answer finished
#   sweep   : router must be stopped: standalone variants (fit, probe, quality each) -> variants.json (resumable)
#   decide  : decision rule -> decision.json, models.ini.g, compose.g (only if mlock wins)
#   compare : router after vs before: exit 0 = speed >= -5 % (prompt and generation) and quality_ok (rollback trigger in chain-g.sh)
#   summary : summary.txt (before/after table, all variants, checks)
# Every measured run writes UTC start/end into DIR/power-marks.csv (label,start,end) for scripts/power-window.sh on fastpi.
import argparse, difflib, glob, json, os, re, statistics, subprocess, sys, threading, time, urllib.request

IMG = "ghcr.io/ggml-org/llama.cpp:server-cuda-v1.1.1@sha256:e401af28fa80f68225d6190cec7e7d4c2743bb14cbfa0ec201a36abf12a4a620"
EVAL_IMG = "bench-evalplus:0.3.1"
MAIN, UNC = "qwen4-35b-a3b", "qwen4-35b-a3b-uncensored"
PROJ = "/home/ai/HomeLab-AI-Server/Docker/Llama-Cpp"
KEYFILE = PROJ + "/secrets/api-keys"
ROUTER = "http://127.0.0.1:8080"
ROUTER_NET = "http://172.30.10.10:8080/v1"
LIMIT = 11571  # MiB = 11.3 GiB, same limit as tune.py / tune-ctx.py / chain-f.py
PORT, CM = 8090, "chaing-main"
CTX_SLOTS = (32768, 49152, 65536)
DRAFTS = (2, 3, 4)
HE_N = 20
STOP_TIMEOUT = 600
SWEEP_CAP_S = 5 * 3600
ROUTER_ONLY = {"alias", "load-on-startup", "stop-timeout", "model-alias"}
MTP_KEYS = {"spec-draft-model", "spec-type", "spec-draft-n-max", "spec-draft-n-min"}
SRC_DIR = "/home/ai/bench/aider/src/aider"

ap = argparse.ArgumentParser()
ap.add_argument("phase", choices=["check", "probe", "quality", "pause", "sweep", "decide", "compare", "summary"])
ap.add_argument("--out", required=True)
ap.add_argument("--ini", default=PROJ + "/models.ini")
ap.add_argument("--label", default="")
a = ap.parse_args()
os.makedirs(a.out, exist_ok=True)
LOG = os.path.join(a.out, "chain-g-detail.log")


def log(*x):
    line = time.strftime("%Y-%m-%dT%H:%M:%SZ ", time.gmtime()) + " ".join(str(i) for i in x)
    print(line, flush=True)
    with open(LOG, "a") as f: f.write(line + "\n")


def utc(t=None):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t if t is not None else time.time()))


def power_mark(label, t0, t1):
    with open(os.path.join(a.out, "power-marks.csv"), "a") as f: f.write("%s,%s,%s\n" % (label, utc(t0), utc(t1)))


def save_json(name, obj):
    json.dump(obj, open(os.path.join(a.out, name), "w"), indent=1)


def load_json(name):
    p = os.path.join(a.out, name)
    return json.load(open(p)) if os.path.exists(p) else None


def sh(cmd, inp=None, timeout=900, env=None):
    try:
        return subprocess.run(cmd, input=inp, capture_output=True, text=True, timeout=timeout, env=env)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(cmd, 124, "", "timeout")


def med(xs):
    xs = [x for x in xs if x is not None]
    return round(statistics.median(xs), 1) if xs else None


# ---------- ini ----------
def read_ini(path):
    secs, cur = {}, None
    for l in open(path).read().split("\n"):
        m = re.match(r"^\[(.+)\]\s*$", l)
        if m:
            cur = m.group(1); secs.setdefault(cur, {}); continue
        if cur is None or not l.strip() or l.lstrip().startswith(";") or "=" not in l: continue
        k, v = l.split("=", 1); secs[cur][k.strip()] = v.strip()
    return secs


def ini_set(lines, section, updates, drop):
    # replace/append keys inside [section], keep comments and order (same as chain-f.py)
    out, on, seen = [], False, set()
    def flush():
        pos = len(out)
        while pos > 0 and (out[pos - 1].strip() == "" or out[pos - 1].lstrip().startswith(";")): pos -= 1
        out[pos:pos] = ["%s = %s" % (k, v) for k, v in updates.items() if k not in seen]
    for l in lines:
        m = re.match(r"^\[(.+)\]\s*$", l)
        if m:
            if on: flush()
            on = m.group(1) == section; out.append(l); continue
        if on and "=" in l and not l.lstrip().startswith(";"):
            k = l.split("=", 1)[0].strip()
            if k in drop: continue
            if k in updates: out.append("%s = %s" % (k, updates[k])); seen.add(k); continue
        out.append(l)
    if on: flush()
    return out


SECS = read_ini(a.ini)
GLOBAL = dict(SECS.get("*", {}))
SRC = dict(SECS.get(MAIN, {}))
PAR = int(SRC.get("parallel", GLOBAL.get("parallel", "1")))
LIVE = dict(ctx_slot=int(SRC.get("ctx-size", "65536")) // PAR, n_cpu_moe=int(SRC.get("n-cpu-moe", "38")),
            mtp="spec-draft-model" in SRC, draft=int(SRC.get("spec-draft-n-max", "2")) if "spec-draft-model" in SRC else None,
            mlock=SRC.get("mlock", GLOBAL.get("mlock", "false")).lower() == "true", parallel=PAR)


def main_flags(v):
    kv = dict(GLOBAL); kv.update(SRC)
    kv.update({"ctx-size": str(v["ctx_slot"] * PAR), "n-cpu-moe": str(v["n_cpu_moe"]), "mlock": "true" if v["mlock"] else "false"})
    if v["mtp"] and v.get("draft"): kv["spec-draft-n-max"] = str(v["draft"])
    out = []
    for k, val in kv.items():
        if k in ROUTER_ONLY or (not v["mtp"] and k in MTP_KEYS): continue
        if val.lower() == "true": out.append("--" + k)
        elif val.lower() == "false": continue
        else: out += ["--" + k, val]
    return out + ["--alias", MAIN, "--host", "0.0.0.0", "--port", "8080"]


def vtag(v):
    return "c%dk-n%d-d%s-m%d" % (v["ctx_slot"] // 1024, v["n_cpu_moe"], v.get("draft") or 0, int(v["mlock"]))


# ---------- prompts ----------
def code_files():
    if not os.path.isdir(SRC_DIR): return []
    fs = sorted(os.path.join(SRC_DIR, f) for f in os.listdir(SRC_DIR) if f.endswith(".py"))
    return [f for f in fs if os.path.getsize(f) > 3000]


FILES = code_files()


def code_blob(i, chars=27000):
    out, k = "", i * 3
    while len(out) < chars and FILES:
        f = FILES[k % len(FILES)]; k += 1
        out += "\n# ---- %s ----\n" % os.path.basename(f) + open(f).read()
    return out[:chars]


SRC_PY = open(os.path.join(SRC_DIR, "models.py")).read() if os.path.exists(os.path.join(SRC_DIR, "models.py")) else ""
# same two prompts as compat/tune-ctx.py, so the numbers line up with the README tuning table
P_SHORT = {"messages": [{"role": "user", "content": "Explain what this Python module does, then propose a refactor of its largest class.\n\n```python\n" + SRC_PY[:18000] + "\n```"}],
           "max_tokens": 256, "temperature": 0, "cache_prompt": False, "chat_template_kwargs": {"enable_thinking": False}}
P_THINK = {"messages": [{"role": "user", "content": "Write a Python function that returns the n-th prime. Be brief."}], "max_tokens": 600, "temperature": 0, "cache_prompt": False}


# ---------- HTTP ----------
def key():
    return open(KEYFILE).readline().strip()


def chat(base, b, k=None, timeout=1800):
    hdr = {"Content-Type": "application/json"}
    if k: hdr["Authorization"] = "Bearer " + k
    rq = urllib.request.Request(base + "/v1/chat/completions", data=json.dumps(b).encode(), headers=hdr)
    t0 = time.time()
    try:
        j = json.load(urllib.request.urlopen(rq, timeout=timeout))
    except Exception as e:
        return dict(err=str(e)[:200], total=round(time.time() - t0, 1))
    t = j.get("timings") or {}
    ch = (j.get("choices") or [{}])[0]; m = ch.get("message") or {}; c = m.get("content") or ""
    return dict(err=None, total=round(time.time() - t0, 1), prompt_n=t.get("prompt_n"), prompt_tps=round(t.get("prompt_per_second", 0), 1),
                gen_n=t.get("predicted_n"), gen_tps=round(t.get("predicted_per_second", 0), 1), draft_n=t.get("draft_n"), draft_acc=t.get("draft_n_accepted"),
                reasoning=bool(m.get("reasoning_content")), tags=bool(re.search(r"</?think>", c)), finish=ch.get("finish_reason"), head=c[:80])


def stream(base, b, k=None, on_first=None, timeout=1800):
    b = dict(b); b["stream"] = True
    hdr = {"Content-Type": "application/json"}
    if k: hdr["Authorization"] = "Bearer " + k
    rq = urllib.request.Request(base + "/v1/chat/completions", data=json.dumps(b).encode(), headers=hdr)
    t0 = time.time(); ttft = None; tim = {}; err = None; fin = None; n = 0
    try:
        with urllib.request.urlopen(rq, timeout=timeout) as r:
            for raw in r:
                line = raw.decode(errors="replace").strip()
                if not line.startswith("data:"): continue
                d = line[5:].strip()
                if d == "[DONE]": break
                try: j = json.loads(d)
                except ValueError: continue
                if j.get("timings"): tim = j["timings"]
                for ch in j.get("choices") or []:
                    if ch.get("finish_reason"): fin = ch["finish_reason"]
                    dl = ch.get("delta") or {}
                    if dl.get("content") or dl.get("reasoning_content"):
                        n += 1
                        if ttft is None:
                            ttft = time.time() - t0
                            if on_first: on_first()
    except Exception as e:
        err = str(e)[:200]
    return dict(err=err, finish=fin, chunks=n, ttft=round(ttft, 1) if ttft is not None else None, total=round(time.time() - t0, 1),
                gen_n=tim.get("predicted_n"), gen_tps=round(tim.get("predicted_per_second", 0), 1))


# ---------- GPU / containers ----------
class Vram(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True); self.peak = 0
        self.p = subprocess.Popen(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits", "-lms", "250"], stdout=subprocess.PIPE, text=True)
    def run(self):
        for line in self.p.stdout:
            try: self.peak = max(self.peak, int(line.strip()))
            except ValueError: pass
    def stop(self):
        self.p.terminate(); self.p.wait(); return self.peak


def vram_now():
    r = sh(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"])
    try: return int(r.stdout.split()[0])
    except (ValueError, IndexError): return 99999


def gpu_free(wait_s=120):
    for _ in range(wait_s // 5):
        if vram_now() < 1024: return True
        time.sleep(5)
    return False


def running(name):
    return sh(["sudo", "docker", "inspect", "-f", "{{.State.Running}}", name]).stdout.strip() == "true"


def start(v):
    sh(["sudo", "docker", "rm", "-f", CM])
    cmd = ["sudo", "docker", "run", "-d", "--name", CM, "--gpus", "all", "-p", "127.0.0.1:%d:8080" % PORT, "-v", "/srv/models:/models:ro"]
    if v["mlock"]: cmd += ["--ulimit", "memlock=-1:-1"]
    r = sh(cmd + [IMG] + main_flags(v))
    if r.returncode != 0:
        log("start failed", r.stderr[-300:]); return False
    t0 = time.time()
    while time.time() - t0 < 1200:
        if not running(CM): return False
        try:
            if urllib.request.urlopen("http://127.0.0.1:%d/health" % PORT, timeout=5).status == 200: return True
        except Exception: pass
        time.sleep(2)
    return False


def stop(logname):
    l = sh(["sudo", "docker", "logs", CM])
    text = l.stdout + l.stderr
    open(os.path.join(a.out, logname), "w").write(text)
    sh(["sudo", "docker", "stop", "-t", "30", CM]); sh(["sudo", "docker", "rm", "-f", CM])
    return text


def last_error(text):
    bad = [l for l in text.splitlines() if re.search(r"error|fail|out of memory|unknown|unsupported", l, re.I)]
    return (bad[-1] if bad else "")[:200]


def log_acceptance(text):
    acc = gen = 0
    for m in re.finditer(r"draft acceptance = [0-9.]+ \(\s*(\d+) accepted /\s*(\d+) generated\)", text):
        acc += int(m.group(1)); gen += int(m.group(2))
    return round(acc / gen, 3) if gen else None


# ---------- measurements ----------
def probe(base, k=None, model=None):
    def b(p):
        p = dict(p)
        if model: p["model"] = model
        return p
    chat(base, b(P_THINK), k)  # warm-up, not counted
    rs, rt = [chat(base, b(P_SHORT), k) for _ in range(3)], [chat(base, b(P_THINK), k) for _ in range(3)]
    errs = [r["err"] for r in rs + rt if r["err"]]
    dn = sum(r.get("draft_n") or 0 for r in rt); da = sum(r.get("draft_acc") or 0 for r in rt)
    return dict(ok=not errs, err=errs[0] if errs else None, prompt_tokens=rs[0].get("prompt_n"),  # leak-check: ok
                prompt_tps=med([r.get("prompt_tps") for r in rs]), gen_tps=med([r.get("gen_tps") for r in rt]), gen_tps_short=med([r.get("gen_tps") for r in rs]),
                draft_acceptance=round(da / dn, 3) if dn else None, think_split=all(r.get("reasoning") and not r.get("tags") for r in rt),
                runs=dict(short=rs, think=rt))


def quality(label, net, base_url, k):
    out = os.path.join(a.out, "he-" + label)
    os.makedirs(out, exist_ok=True)
    env = dict(os.environ, OPENAI_API_KEY=k or "none")
    t0 = time.time()
    g = sh(["sudo", "--preserve-env=OPENAI_API_KEY", "docker", "run", "--rm"] + net + ["--user", "1000:1000", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "-e", "OPENAI_API_KEY", "-e", "BENCH_MAX_TOKENS=16384", "-v", out + ":/work", "-v", "/home/ai/bench/evalplus/gen.py:/gen.py:ro", "-w", "/work", EVAL_IMG,
            "python", "/gen.py", "--model", MAIN, "--dataset", "humaneval", "--backend", "openai", "--base_url", base_url, "--greedy", "--root", "/work/gen",
            "--id_range", "[0,%d]" % HE_N], timeout=4 * 3600, env=env)
    open(os.path.join(out, "gen.log"), "w").write(g.stdout[-20000:] + g.stderr[-20000:])
    samples = [s for s in glob.glob(out + "/gen/humaneval/*.jsonl") if not s.endswith(".raw.jsonl")]
    res = dict(label=label, problems=HE_N, gen_rc=g.returncode, gen_s=round(time.time() - t0))
    if not samples:
        res.update(ok=False, err="no samples"); return res
    sin = "/work/gen/humaneval/" + os.path.basename(samples[0])
    sh(["cp", "/home/ai/bench/evalplus/pad.py", out + "/pad.py"])
    sh(["sudo", "docker", "run", "--rm", "--network", "none", "--user", "1000:1000", "--cap-drop", "ALL", "-e", "HOME=/tmp", "-v", out + ":/work", "-w", "/work", EVAL_IMG,
        "python", "/work/pad.py", sin, "/work/padded.jsonl"])
    e = sh(["sudo", "docker", "run", "--rm", "--network", "none", "--user", "1000:1000", "--tmpfs", "/tmp:rw,size=512m", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "--cpus", "4", "--memory", "8g", "--memory-swap", "8g", "--pids-limit", "512", "-e", "HOME=/tmp", "-v", out + ":/work", "-w", "/work", EVAL_IMG,
            "evalplus.evaluate", "--dataset", "humaneval", "--samples", "/work/padded.jsonl", "--parallel", "4"], timeout=3600)
    open(os.path.join(out, "eval.log"), "w").write(e.stdout[-20000:] + e.stderr[-20000:])
    r = glob.glob(out + "/*_eval_results.json") + glob.glob(out + "/gen/humaneval/*_eval_results.json")
    ev = {kk: vv for kk, vv in (json.load(open(r[0]))["eval"] if r else {}).items() if int(kk.split("/")[1]) < HE_N}
    times = [json.loads(l) for l in open(out + "/problem_times.jsonl")] if os.path.exists(out + "/problem_times.jsonl") else []
    res.update(ok=len(ev) == HE_N, evaluated=len(ev), base_passed=sum(1 for v in ev.values() if v[0]["base_status"] == "pass"),
               plus_passed=sum(1 for v in ev.values() if v[0]["plus_status"] == "pass"), truncated=sum(1 for t in times if t.get("finish_reason") == "length"),
               avg_secs=round(sum(t["secs"] for t in times) / max(len(times), 1), 1), avg_tokens=round(sum(t["completion_tokens"] for t in times) / max(len(times), 1)))  # leak-check: ok
    return res


def fit(v):
    # load + PAR concurrent 8k prompts + one prompt filling 70 % of a slot (same as chain-f.py fit_test); container keeps running when ok
    if not gpu_free():
        return dict(status="gpu-busy", vram_peak_mib=None, note="GPU not free (%d MiB used)" % vram_now())
    vr = Vram(); vr.start(); t0 = time.time()
    ok = start(v)
    res = dict(status="load-failed", load_s=round(time.time() - t0, 1), note="")
    if ok:
        base = "http://127.0.0.1:%d" % PORT; rs = []
        th = [threading.Thread(target=lambda i=i: rs.append(chat(base, {"messages": [{"role": "user", "content": "Summarize this code.\n\n```python\n" + code_blob(900 + i) + "\n```"}],
                                                                         "max_tokens": 128, "temperature": 0, "cache_prompt": False, "chat_template_kwargs": {"enable_thinking": False}})))
              for i in range(PAR)]
        for t in th: t.start()
        for t in th: t.join()
        lr = chat(base, {"messages": [{"role": "user", "content": "Below is Python code. In one sentence: which file names appear in the headers?\n\n```python\n" + code_blob(950, int(v["ctx_slot"] * 3.3 * 0.7)) + "\n```"}],
                         "max_tokens": 64, "temperature": 0, "cache_prompt": False, "chat_template_kwargs": {"enable_thinking": False}})
        res["long_prompt_tokens"] = lr.get("prompt_n")
        bad = [r for r in rs if r["err"] or not r.get("gen_n")]
        if bad: res.update(status="request-failed", note=str(bad[0]["err"])[:200])
        elif lr["err"] or not lr.get("gen_n"): res.update(status="long-failed", note=str(lr["err"])[:200])
        else: res["status"] = "ok"
    res["vram_peak_mib"] = vr.stop()
    if res["status"] == "ok" and res["vram_peak_mib"] > LIMIT: res["status"] = "over-limit"
    if res["status"] != "ok":
        res["note"] = res["note"] or last_error(stop("fit-%s.log" % vtag(v)))
    log("FIT", vtag(v), json.dumps(res))
    return res


def measure(v, label):
    # fit, then probe + HumanEval+ 20 on the same container; VRAM peak over all of it
    t0 = time.time()
    f = fit(v)
    row = dict(v, tag=vtag(v), label=label, fit=f["status"], load_s=f.get("load_s"), vram_peak_mib=f.get("vram_peak_mib"), note=f.get("note", ""), start=utc(t0))
    if f["status"] == "ok":
        vr = Vram(); vr.start()
        row["probe"] = probe("http://127.0.0.1:%d" % PORT)
        row["quality"] = quality(vtag(v), ["--network", "container:" + CM], "http://127.0.0.1:8080/v1", None)
        row["vram_peak_mib"] = max(row["vram_peak_mib"] or 0, vr.stop())
        text = stop("server-%s.log" % vtag(v))
        if row["probe"].get("draft_acceptance") is None and v["mtp"]: row["probe"]["draft_acceptance"] = log_acceptance(text)
        if v["mlock"] and re.search(r"failed to mlock|mlock.*(fail|error)", text, re.I): row["note"] = "mlock failed: " + last_error(text)
    row["end"] = utc(); power_mark(label, t0, time.time())
    log("VARIANT", json.dumps({k: row[k] for k in row if k not in ("probe", "quality")}),
        json.dumps({k: (row.get("probe") or {}).get(k) for k in ("prompt_tps", "gen_tps", "draft_acceptance")}),
        json.dumps({k: (row.get("quality") or {}).get(k) for k in ("base_passed", "plus_passed", "truncated")}))
    return row


def lowest_fit(ctx_slot, start_n, base):
    # lowest n-cpu-moe that fits VRAM at this ctx (tune.py approach: step down while the peak stays <= limit; up first if the start does not fit)
    v = dict(base, ctx_slot=ctx_slot, n_cpu_moe=start_n)
    n = start_n
    while n <= 47:
        r = fit(dict(v, n_cpu_moe=n))
        sh(["sudo", "docker", "rm", "-f", CM])
        if r["status"] == "ok": break
        if r["status"] == "gpu-busy": return None
        n += 1
    else:
        return None
    best = n
    for m in range(n - 1, max(n - 9, -1), -1):
        r = fit(dict(v, n_cpu_moe=m))
        sh(["sudo", "docker", "rm", "-f", CM])
        if r["status"] != "ok": break
        best = m
    return best


# ---------- decision ----------
def quality_ok(q, ref):
    # 20 problems, greedy: one flipped problem (5 points) is run-to-run noise (MTP and batch sizes change float rounding), two are a loss
    if not q or not q.get("ok") or not ref or not ref.get("ok"): return False
    return q["base_passed"] >= ref["base_passed"] - 1 and q["plus_passed"] >= ref["plus_passed"] - 1 and q["truncated"] <= ref["truncated"]


def faster(p, ref):
    # >= 5 % faster generation without losing > 5 % prompt speed, or >= 5 % faster prompt without losing > 2 % generation
    if not p or not p.get("ok") or not ref: return False
    g, pp, g0, pp0 = p["gen_tps"] or 0, p["prompt_tps"] or 0, ref["gen_tps"] or 0, ref["prompt_tps"] or 0
    return (g >= 1.05 * g0 and pp >= 0.95 * pp0) or (pp >= 1.05 * pp0 and g >= 0.98 * g0)


def usable(r, s0):
    return (r.get("fit") == "ok" and (r.get("vram_peak_mib") or 99999) <= LIMIT and r.get("probe", {}).get("ok") and r["probe"].get("think_split")
            and quality_ok(r.get("quality"), s0.get("quality")) and not r.get("note", "").startswith("mlock failed"))


# ---------- phases ----------
def phase_sweep():
    rows = load_json("variants.json") or {}
    t_start = time.time()
    def run(v, label):
        if vtag(v) in rows: return rows[vtag(v)]
        if time.time() - t_start > SWEEP_CAP_S:
            log("CAP reached, skipping", vtag(v)); return None
        r = measure(v, label); rows[vtag(v)] = r; save_json("variants.json", rows); time.sleep(20); return r
    s0v = dict(ctx_slot=LIVE["ctx_slot"], n_cpu_moe=LIVE["n_cpu_moe"], mtp=LIVE["mtp"], draft=LIVE["draft"], mlock=LIVE["mlock"])
    s0 = run(s0v, "S0-live")
    if not s0 or not usable(s0, s0):
        log("S0 (live config, standalone) not usable: no comparison possible"); save_json("variants.json", rows); return 1
    best = s0
    # 1. ctx per slot with the lowest n-cpu-moe that fits; below the live ctx: measured, never applied automatically (clients are set to 64k)
    fits = load_json("fits.json") or {}
    for c in CTX_SLOTS:
        if str(c) not in fits:
            fits[str(c)] = lowest_fit(c, LIVE["n_cpu_moe"], s0v); save_json("fits.json", fits)
        n = fits[str(c)]
        if n is None: log("ctx %dk: no n-cpu-moe fits" % (c // 1024)); continue
        r = run(dict(s0v, ctx_slot=c, n_cpu_moe=n), "ctx%dk" % (c // 1024))
        if r and c >= LIVE["ctx_slot"] and usable(r, s0) and faster(r["probe"], best["probe"]): best = r
    # 2. MTP draft length on the best so far
    if LIVE["mtp"]:
        for d in DRAFTS:
            r = run(dict(ctx_slot=best["ctx_slot"], n_cpu_moe=best["n_cpu_moe"], mtp=True, draft=d, mlock=best["mlock"]), "draft%d" % d)
            if r and usable(r, s0) and faster(r["probe"], best["probe"]): best = r
    # 3. mlock on/off on the best so far
    for m in (False, True):
        r = run(dict(ctx_slot=best["ctx_slot"], n_cpu_moe=best["n_cpu_moe"], mtp=best["mtp"], draft=best["draft"], mlock=m), "mlock%d" % m)
        if r and usable(r, s0) and faster(r["probe"], best["probe"]): best = r
    save_json("variants.json", rows); save_json("best.json", {"tag": best["tag"], "s0": s0["tag"]})
    return 0


def new_ini(best):
    lines = open(a.ini).read().rstrip("\n").split("\n")
    upd = {"ctx-size": str(best["ctx_slot"] * PAR), "n-cpu-moe": str(best["n_cpu_moe"])}
    if best["mtp"] and best.get("draft"): upd["spec-draft-n-max"] = str(best["draft"])
    if best["mlock"]: upd["mlock"] = "true"
    for sec in (MAIN, UNC):
        lines = ini_set(lines, sec, upd, set() if best["mlock"] else {"mlock"})
    lines = ini_set(lines, "*", {"stop-timeout": str(STOP_TIMEOUT)}, set())
    i = lines.index("stop-timeout = %d" % STOP_TIMEOUT)
    note = "; %d s: a model switch waits for the running answer (16k tokens at ~30 tok/s = ~550 s) instead of cutting it after 30 s (chain G)" % STOP_TIMEOUT
    if note not in lines: lines.insert(i, note)
    lines.insert(lines.index("[%s]" % MAIN) + 1, "; chain G %s: ctx %dk per slot, n-cpu-moe %d, MTP draft %s, mlock %s (results %s)" % (
        time.strftime("%Y-%m-%d"), best["ctx_slot"] // 1024, best["n_cpu_moe"], best.get("draft") if best["mtp"] else "off", "on" if best["mlock"] else "off", a.out))
    return "\n".join(lines) + "\n"


def compose_mlock(text):
    if "memlock" in text: return text
    anchor = "    security_opt:\n      - no-new-privileges:true\n"
    if anchor not in text: raise SystemExit("compose: anchor for ulimits not found")
    return text.replace(anchor, anchor + "    # mlock = true in models.ini needs an unlimited lock limit (chain G)\n    ulimits:\n      memlock:\n        soft: -1\n        hard: -1\n", 1)


def phase_decide():
    rows = load_json("variants.json") or {}; b = load_json("best.json")
    if not b or b["tag"] not in rows:
        log("no sweep result: models.ini.g = live config + stop-timeout only")
        best = dict(LIVE, tag="live (no sweep result)")
    else:
        best = rows[b["tag"]]
    d = dict(tag=best["tag"], ctx_slot=best["ctx_slot"], n_cpu_moe=best["n_cpu_moe"], mtp=best["mtp"], draft=best.get("draft"), mlock=best["mlock"],
             changed=bool(b) and best["tag"] != b["s0"], stop_timeout=STOP_TIMEOUT, api_port="127.0.0.1:8080")
    open(os.path.join(a.out, "models.ini.g"), "w").write(new_ini(best))
    if best["mlock"]:
        open(os.path.join(a.out, "compose.g"), "w").write(compose_mlock(open(PROJ + "/docker-compose.yaml").read()))
    save_json("decision.json", d); log("DECIDE", json.dumps(d))
    return 0


def phase_check():
    bad = 0
    def chk(name, cond, info=""):
        nonlocal bad
        print("%-4s %s %s" % ("ok" if cond else "FAIL", name, info)); bad += 0 if cond else 1
    chk("ini sections", MAIN in SECS and UNC in SECS, a.ini)
    chk("live config", True, json.dumps(LIVE))
    chk("key file", os.access(KEYFILE, os.R_OK))
    chk("aider src (prompts)", len(FILES) > 5 and len(SRC_PY) > 18000, "%d files" % len(FILES))
    chk("evalplus gen/pad", os.path.exists("/home/ai/bench/evalplus/gen.py") and os.path.exists("/home/ai/bench/evalplus/pad.py"))
    for img in (IMG, EVAL_IMG):
        chk("image " + img.split("@")[0], sh(["sudo", "docker", "image", "inspect", img]).returncode == 0)
    chk("port %d free" % PORT, sh(["bash", "-c", "ss -ltnH 'sport = :%d' | grep -q ." % PORT]).returncode != 0)
    chk("no %s container" % CM, not running(CM))
    chk("nvidia-smi", vram_now() < 99999, "%d MiB used now" % vram_now())
    for c in CTX_SLOTS:
        print("     flags ctx %dk: %s" % (c // 1024, " ".join(main_flags(dict(LIVE, ctx_slot=c)))))
    print("     fit prompt chars at 64k: %d (~%d tokens)" % (len(code_blob(950, int(65536 * 3.3 * 0.7))), int(65536 * 0.7)))
    sample = dict(LIVE, ctx_slot=LIVE["ctx_slot"], n_cpu_moe=LIVE["n_cpu_moe"] - 1, draft=3 if LIVE["mtp"] else None, mlock=True)
    txt = new_ini(sample)
    chk("models.ini.g sample (n-1, draft 3, mlock)", "stop-timeout = %d" % STOP_TIMEOUT in txt and read_ini_text(txt)[MAIN].get("mlock") == "true")
    open(os.path.join(a.out, "models.ini.g.sample"), "w").write(txt)
    sys.stdout.writelines(difflib.unified_diff(open(a.ini).read().splitlines(True), txt.splitlines(True), "models.ini", "models.ini.g (sample)"))
    ctext = open(PROJ + "/docker-compose.yaml").read()
    sys.stdout.writelines(difflib.unified_diff(ctext.splitlines(True), compose_mlock(ctext).splitlines(True), "docker-compose.yaml", "compose.g (only if mlock wins)"))
    etext = open(PROJ + "/.env").read()
    chk(".env API_PORT line", re.search(r"^API_PORT=", etext, re.M) is not None, re.search(r"^API_PORT=.*$", etext, re.M).group(0) if re.search(r"^API_PORT=", etext, re.M) else "")
    print("     decision rule: quality_ok(base,plus >= S0-1, truncated <= S0), faster(gen +5 %% & prompt -5 %% max, or prompt +5 %% & gen -2 %% max), VRAM <= %d MiB" % LIMIT)
    q0 = dict(ok=True, base_passed=19, plus_passed=18, truncated=0)
    chk("rule self-test", quality_ok(dict(q0, plus_passed=17), q0) and not quality_ok(dict(q0, plus_passed=16), q0)
        and faster(dict(ok=True, gen_tps=43.1, prompt_tps=790), dict(gen_tps=41, prompt_tps=792)) and not faster(dict(ok=True, gen_tps=42.9, prompt_tps=792), dict(gen_tps=41, prompt_tps=792)))
    return 1 if bad else 0


def read_ini_text(t):
    p = os.path.join(a.out, ".tmp.ini"); open(p, "w").write(t); r = read_ini(p); os.remove(p); return r


def phase_probe():
    vr = Vram(); vr.start(); t0 = time.time()
    p = probe(ROUTER, key(), MAIN)
    p["vram_peak_mib"] = vr.stop(); power_mark("probe-" + a.label, t0, time.time())
    if p.get("draft_acceptance") is None and LIVE["mtp"]:
        l = sh(["sudo", "docker", "logs", "--since", utc(t0), "llama-server"]); p["draft_acceptance"] = log_acceptance(l.stdout + l.stderr)
    save_json("probe-%s.json" % a.label, p); log("PROBE", a.label, json.dumps({k: v for k, v in p.items() if k != "runs"}))
    return 0 if p["ok"] else 1


def phase_quality():
    t0 = time.time()
    q = quality(a.label, ["--network", "ai"], ROUTER_NET, key())
    power_mark("quality-" + a.label, t0, time.time())
    save_json("quality-%s.json" % a.label, q); log("QUALITY", a.label, json.dumps(q))
    return 0 if q.get("ok") else 1


def phase_pause():
    k = key(); res = {}
    A = {"model": MAIN, "messages": [{"role": "user", "content": "Count from 1 to 2000, one number per line, nothing else."}], "max_tokens": 2400, "temperature": 0,
         "cache_prompt": False, "chat_template_kwargs": {"enable_thinking": False}}
    Bq = {"model": UNC, "messages": [{"role": "user", "content": "Say hello in one word."}], "max_tokens": 32, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    started = threading.Event()
    def second():
        started.wait(600); time.sleep(5); res["b_sent"] = utc(); res["b"] = chat(ROUTER, Bq, k)
    th = threading.Thread(target=second); th.start()
    t0 = time.time()
    res["a"] = stream(ROUTER, A, k, on_first=started.set)
    started.set(); th.join()
    res["a_complete"] = res["a"]["err"] is None and res["a"]["finish"] in ("stop", "length")
    res["b_ok"] = (res.get("b") or {}).get("err") is None
    back = chat(ROUTER, {"model": MAIN, "messages": [{"role": "user", "content": "Say ok."}], "max_tokens": 8, "chat_template_kwargs": {"enable_thinking": False}}, k)
    res["main_back"] = back["err"] is None
    power_mark("pause-" + a.label, t0, time.time())
    save_json("pause-%s.json" % a.label, res); log("PAUSE", a.label, json.dumps(res))
    return 0 if res["a_complete"] and res["b_ok"] and res["main_back"] else 1


def phase_compare():
    pb, pa = load_json("probe-router-before.json"), load_json("probe-router-after.json")
    qb, qa = load_json("quality-router-before.json"), load_json("quality-router-after.json")
    if not (pb and pb.get("ok")) or not (qb and qb.get("ok")):
        print("compare: no usable router baseline, speed/quality compare skipped"); return 0
    sp = bool(pa and pa.get("ok")) and (pa["gen_tps"] or 0) >= 0.95 * (pb["gen_tps"] or 0) and (pa["prompt_tps"] or 0) >= 0.95 * (pb["prompt_tps"] or 0)
    ql = quality_ok(qa, qb)
    print("compare: speed %s (gen %s -> %s, prompt %s -> %s), quality %s (%s -> %s)" % ("ok" if sp else "WORSE", pb.get("gen_tps"), (pa or {}).get("gen_tps"), pb.get("prompt_tps"),
          (pa or {}).get("prompt_tps"), "ok" if ql else "LOWER", (qb.get("base_passed"), qb.get("plus_passed")), ((qa or {}).get("base_passed"), (qa or {}).get("plus_passed"))))
    return 0 if sp and ql else 1


def phase_summary():
    rows = load_json("variants.json") or {}; d = load_json("decision.json") or {}
    pb, pa = load_json("probe-router-before.json") or {}, load_json("probe-router-after.json") or {}
    qb, qa = load_json("quality-router-before.json") or {}, load_json("quality-router-after.json") or {}
    xb, xa = load_json("pause-before.json") or {}, load_json("pause-after.json") or {}
    def pr(p, k): return "-" if not p or p.get(k) is None else p[k]
    def he(q): return "-" if not q or not q.get("ok") else "%d/%d / %d/%d" % (q["base_passed"], HE_N, q["plus_passed"], HE_N)
    def ps(x): return "-" if not x else ("answer finished" if x.get("a_complete") else "answer CUT (%s, %s chunks)" % (x["a"].get("err") or x["a"].get("finish"), x["a"].get("chunks")))
    S = ["CHAIN G SUMMARY " + utc(), "",
         "Rule: a variant wins if quality holds (HumanEval+ first %d, greedy, thinking on: base and plus each >= S0 - 1, no more truncations) and it is faster" % HE_N,
         "(generation >= +5 %% with prompt >= -5 %%, or prompt >= +5 %% with generation >= -2 %%), VRAM peak <= %d MiB; ctx below the live %dk per slot is measured, not applied (clients use 64k)." % (LIMIT, LIVE["ctx_slot"] // 1024),
         "Order: S0 = live -> ctx 32/48/64k (lowest n-cpu-moe that fits) -> MTP draft 2/3/4 -> mlock off/on, each step on the best so far.", "",
         "Router before/after (same probes, model %s):" % MAIN,
         "| | settings | prompt tok/s | gen tok/s (thinking) | gen tok/s (after 4.5k prompt) | MTP acceptance | HumanEval 20 / HumanEval+ 20 | VRAM peak MiB | pause repro |",
         "|---|---|---|---|---|---|---|---|---|",
         "| before | %s | %s | %s | %s | %s | %s | %s | %s |" % ("ctx %dk/slot x%d, n-cpu-moe %d, draft %s, mlock %s, stop-timeout %s" % (LIVE["ctx_slot"] // 1024, PAR, LIVE["n_cpu_moe"], LIVE["draft"], LIVE["mlock"], GLOBAL.get("stop-timeout")),
                                                    pr(pb, "prompt_tps"), pr(pb, "gen_tps"), pr(pb, "gen_tps_short"), pr(pb, "draft_acceptance"), he(qb), pr(pb, "vram_peak_mib"), ps(xb)),
         "| after | %s | %s | %s | %s | %s | %s | %s | %s |" % ("ctx %sk/slot x%d, n-cpu-moe %s, draft %s, mlock %s, stop-timeout %s" % ((d.get("ctx_slot") or 0) // 1024, PAR, d.get("n_cpu_moe"), d.get("draft"), d.get("mlock"), d.get("stop_timeout")),
                                                   pr(pa, "prompt_tps"), pr(pa, "gen_tps"), pr(pa, "gen_tps_short"), pr(pa, "draft_acceptance"), he(qa), pr(pa, "vram_peak_mib"), ps(xa)),
         "", "Standalone variants (container %s, router stopped):" % CM,
         "| variant | step | fit | VRAM peak MiB | prompt tok/s | gen tok/s | MTP acceptance | HE 20 / HE+ 20 | HE s/problem | note |", "|---|---|---|---|---|---|---|---|---|---|"]
    for r in rows.values():
        p, q = r.get("probe") or {}, r.get("quality") or {}
        S.append("| %s | %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (r["tag"] + (" **chosen**" if r["tag"] == d.get("tag") else ""), r.get("label"), r.get("fit"), r.get("vram_peak_mib"),
                 pr(p, "prompt_tps"), pr(p, "gen_tps"), pr(p, "draft_acceptance"), he(q), pr(q, "avg_secs"), r.get("note", "")))
    S += ["", "Lowest n-cpu-moe that fits per ctx/slot: " + json.dumps(load_json("fits.json") or {}), "", "Decision: " + json.dumps(d), ""]
    for f in ("checks.txt", "owui.txt", "pill.txt"):
        p = os.path.join(a.out, f)
        if os.path.exists(p): S += ["%s:" % f] + open(p).read().rstrip("\n").split("\n") + [""]
    S += ["Power windows: power-marks.csv (scripts/power-window.sh on fastpi)."]
    open(os.path.join(a.out, "summary.txt"), "w").write("\n".join(S) + "\n")
    print("\n".join(S))
    return 0


sys.exit({"check": phase_check, "probe": phase_probe, "quality": phase_quality, "pause": phase_pause, "sweep": phase_sweep, "decide": phase_decide, "compare": phase_compare, "summary": phase_summary}[a.phase]())
