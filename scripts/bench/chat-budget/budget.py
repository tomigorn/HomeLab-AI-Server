#!/usr/bin/env python3
# Picks the chat thinking budget (spec docs/specs/default-chat.md item 1): per budget HumanEval+ first 20 (greedy) and 10 fixed questions (default sampling, time to the full answer). Run on ai-server:
#   python3 scripts/bench/chat-budget/budget.py --out /home/ai/bench/results/chat-budget [--budgets 1024,1536,2048,8192] [--repeat N] [--questions-only]
# Rule: the fastest budget whose HumanEval+ base and plus are each >= the 8192 run - 1 and whose questions are all right.
import argparse
import glob
import json
import os
import subprocess
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
KEY_FILE = os.path.expanduser("~/HomeLab-AI-Server/Docker/Llama-Cpp/secrets/api-keys")
QUEUE = "http://127.0.0.1:8080"
QUEUE_NET = "http://172.30.10.10:8080/v1"
MODEL = "qwen4-35b-a3b"
EVAL_IMG = "bench-evalplus:0.3.1"
EVALPLUS = "/home/ai/bench/evalplus"
HE_N = 20
QUESTIONS = [
    ("What is the capital of Australia?", ["canberra"]),
    ("What is the chemical symbol for gold?", ["au"]),
    ("In which year did the Berlin Wall fall?", ["1989"]),
    ("Who wrote the novel 'The Trial' (Der Process)?", ["kafka"]),
    ("How many bones does an adult human have?", ["206"]),
    ("What is the boiling point of water at sea level in degrees Fahrenheit?", ["212"]),
    ("A train leaves at 14:35 and the trip takes 2 h 50 min. When does it arrive?", ["17:25"]),
    ("How many letters r are in the word strawberry?", ["3", "three"]),
    ("Which number is larger, 9.11 or 9.9?", ["9.9"]),
    ("What is 17 times 23?", ["391"]),
]


def sh(cmd, env=None, timeout=None):
    return subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=timeout)


def ask(key, question, budget):
    body = {"model": MODEL, "stream": False, "max_tokens": 4096 + budget, "reasoning_budget_tokens": budget, "messages": [{"role": "user", "content": question}]}
    req = urllib.request.Request(QUEUE + "/v1/chat/completions", json.dumps(body).encode(), {
        "Authorization": "Bearer " + key, "Content-Type": "application/json", "X-Queue-Class": "background", "X-Queue-User": "chat-budget"})
    t0 = time.time()
    with urllib.request.urlopen(req, timeout=1800) as r:
        d = json.load(r)
    return d["choices"][0]["message"].get("content") or "", round(time.time() - t0, 1), d.get("usage", {}).get("completion_tokens")


def questions(key, budget):
    rows = []
    for q, want in QUESTIONS:
        answer, secs, tokens = ask(key, q, budget)  # leak-check: ok
        rows.append(dict(q=q, ok=any(w in answer.lower() for w in want), secs=secs, tokens=tokens, answer=answer[-200:]))
    return dict(right=sum(r["ok"] for r in rows), avg_secs=round(sum(r["secs"] for r in rows) / len(rows), 1), max_secs=max(r["secs"] for r in rows), rows=rows)


def humaneval(key, budget, out):
    os.makedirs(out, exist_ok=True)
    env = dict(os.environ, OPENAI_API_KEY=key)
    t0 = time.time()
    sh(["sudo", "--preserve-env=OPENAI_API_KEY", "docker", "run", "--rm", "--network", "ai", "--user", "1000:1000", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
        "-e", "OPENAI_API_KEY", "-e", "BENCH_MAX_TOKENS=16384", "-e", "BENCH_EXTRA_BODY=" + json.dumps({"reasoning_budget_tokens": budget}),  # leak-check: ok
        "-v", out + ":/work", "-v", EVALPLUS + "/gen.py:/gen.py:ro", "-v", HERE + "/gen_budget.py:/gen_budget.py:ro", "-w", "/work", EVAL_IMG,
        "python", "/gen_budget.py", "--model", MODEL, "--dataset", "humaneval", "--backend", "openai", "--base_url", QUEUE_NET, "--greedy", "--root", "/work/gen",
        "--id_range", "[0,%d]" % HE_N], env=env, timeout=4 * 3600)
    samples = [s for s in glob.glob(out + "/gen/humaneval/*.jsonl") if not s.endswith(".raw.jsonl")]
    if not samples:
        return dict(ok=False, err="no samples")
    sh(["cp", EVALPLUS + "/pad.py", out + "/pad.py"])
    sh(["sudo", "docker", "run", "--rm", "--network", "none", "--user", "1000:1000", "--cap-drop", "ALL", "-e", "HOME=/tmp", "-v", out + ":/work", "-w", "/work", EVAL_IMG,
        "python", "/work/pad.py", "/work/gen/humaneval/" + os.path.basename(samples[0]), "/work/padded.jsonl"])
    sh(["sudo", "docker", "run", "--rm", "--network", "none", "--user", "1000:1000", "--tmpfs", "/tmp:rw,size=512m", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
        "--cpus", "4", "--memory", "8g", "--memory-swap", "8g", "--pids-limit", "512", "-e", "HOME=/tmp", "-v", out + ":/work", "-w", "/work", EVAL_IMG,
        "evalplus.evaluate", "--dataset", "humaneval", "--samples", "/work/padded.jsonl", "--parallel", "4"], timeout=3600)
    r = glob.glob(out + "/*_eval_results.json") + glob.glob(out + "/gen/humaneval/*_eval_results.json")
    ev = {k: v for k, v in (json.load(open(r[0]))["eval"] if r else {}).items() if int(k.split("/")[1]) < HE_N}
    times = [json.loads(line) for line in open(out + "/problem_times.jsonl")] if os.path.exists(out + "/problem_times.jsonl") else []
    return dict(ok=len(ev) == HE_N, base=sum(v[0]["base_status"] == "pass" for v in ev.values()), plus=sum(v[0]["plus_status"] == "pass" for v in ev.values()),
                avg_secs=round(sum(t["secs"] for t in times) / max(len(times), 1), 1), avg_tokens=round(sum(t["completion_tokens"] for t in times) / max(len(times), 1)),  # leak-check: ok
                truncated=sum(t.get("finish_reason") == "length" for t in times), gen_s=round(time.time() - t0))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--out", required=True)
    p.add_argument("--budgets", default="1024,1536,2048,8192")
    p.add_argument("--repeat", type=int, default=1, help="question rounds per budget (sampling varies the answer length)")
    p.add_argument("--questions-only", action="store_true")
    a = p.parse_args()
    key = open(KEY_FILE).readline().strip()
    os.makedirs(a.out, exist_ok=True)
    results = {}
    budgets = [int(x) for x in a.budgets.split(",")]
    for r in range(a.repeat):
        for b in budgets:
            q = questions(key, b)
            results.setdefault(b, dict(questions=[]))["questions"].append(q)
            if r == 0 and not a.questions_only:
                results[b]["humaneval"] = humaneval(key, b, os.path.join(a.out, f"he-{b}"))
            json.dump(results, open(os.path.join(a.out, "results.json"), "w"), indent=1)
            h = results[b].get("humaneval") or {}
            print(f"round {r + 1} budget {b}: questions {q['right']}/10 avg {q['avg_secs']} s max {q['max_secs']} s | HumanEval+ 20 base {h.get('base')} plus {h.get('plus')} avg {h.get('avg_secs')} s {h.get('avg_tokens')} tokens", flush=True)
    for b in budgets:
        qs = results[b]["questions"]
        secs = [row["secs"] for q in qs for row in q["rows"]]
        print(f"budget {b}: {sum(q['right'] for q in qs)}/{10 * len(qs)} right, avg {sum(secs) / len(secs):.1f} s, over 15 s: {sum(s > 15 for s in secs)}/{len(secs)}", flush=True)


if __name__ == "__main__":
    main()
