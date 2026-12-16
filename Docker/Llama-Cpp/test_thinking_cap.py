#!/usr/bin/env python3
# Live check that the thinking cap holds through the fair queue (spec docs/specs/default-chat.md, "First step"). Run on ai-server:
#   python3 Docker/Llama-Cpp/test_thinking_cap.py [default|capped|parallel|all] [--model ID]
# default: a request without reasoning_budget_tokens stays under the server default (models.ini reasoning-budget); capped/parallel: a per-request cap holds, also on 3 slots at once.
import argparse
import concurrent.futures as cf
import json
import os
import sys
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
KEY = open(os.path.join(HERE, "secrets", "api-keys")).readline().strip()
Q = "http://127.0.0.1:8080"
SERVER_DEFAULT = 8192
SMALL = 512
# the budget counts tokens before the end-of-thinking tag; the tag and a few template tokens come on top
MARGIN = 32
LONG = "Without writing code, list every prime between 1 and 3000 by hand: run the sieve step by step in your head, then double-check each number by trial division and recount them. Think very thoroughly."
SHORT = "Prove that there are infinitely many primes p with p mod 4 == 3, then list the first 30 such primes and verify each one carefully."


def ask(model, prompt, extra, max_tokens):
    body = {"model": model, "stream": True, "max_tokens": max_tokens, "messages": [{"role": "user", "content": prompt}], **extra}
    req = urllib.request.Request(Q + "/v1/chat/completions", json.dumps(body).encode(), {
        "Authorization": "Bearer " + KEY, "Content-Type": "application/json",
        "X-Queue-Class": "background", "X-Queue-User": "thinking-cap-test"})
    reasoning, t0 = [], time.time()
    with urllib.request.urlopen(req, timeout=1800) as r:
        for line in r:
            line = line.decode().strip()
            if not line.startswith("data: ") or line == "data: [DONE]":
                continue
            for ch in json.loads(line[6:]).get("choices", []):
                reasoning.append(ch.get("delta", {}).get("reasoning_content") or "")
    text = "".join(reasoning)
    req = urllib.request.Request(Q + "/tokenize", json.dumps({"model": model, "content": text}).encode(), {
        "Authorization": "Bearer " + KEY, "Content-Type": "application/json", "X-Queue-Class": "background"})
    with urllib.request.urlopen(req, timeout=600) as r:
        return len(json.load(r)["tokens"]), round(time.time() - t0)


def check(name, tokens, cap, secs):
    ok = tokens <= cap + MARGIN
    print(f"{'ok  ' if ok else 'FAIL'}  {name}: {tokens} thinking tokens (cap {cap}), {secs} s", flush=True)
    return ok


def main():
    p = argparse.ArgumentParser()
    p.add_argument("case", nargs="?", default="all", choices=["default", "capped", "parallel", "all"])
    p.add_argument("--model", default="qwen4-35b-a3b")
    a = p.parse_args()
    ok = True
    if a.case in ("capped", "all"):
        tokens, secs = ask(a.model, SHORT, {"reasoning_budget_tokens": SMALL}, 4000)  # leak-check: ok
        ok &= check("capped", tokens, SMALL, secs)
    if a.case in ("parallel", "all"):
        with cf.ThreadPoolExecutor(3) as ex:
            runs = ex.map(lambda _: ask(a.model, SHORT, {"reasoning_budget_tokens": SMALL}, 4000), range(3))  # leak-check: ok
            for i, (tokens, secs) in enumerate(runs):
                ok &= check(f"parallel {i + 1}/3", tokens, SMALL, secs)
    if a.case in ("default", "all"):
        tokens, secs = ask(a.model, LONG, {}, SERVER_DEFAULT + 4000)
        ok &= check("no cap sent, server default", tokens, SERVER_DEFAULT, secs)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
