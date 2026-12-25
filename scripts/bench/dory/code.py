"""Every 4th HumanEval+ problem against the running Dory server, four at a time: python3 code.py <url> <out dir> <problems.json> <thinking tokens, -1 = free, 0 = off> <temperature>"""
import json
import sys
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor

url, out, problems, budget, temperature = sys.argv[1:]
budget = int(budget)
ASK = "Please provide a self-contained Python script that solves the following problem in a markdown code block:"
with open(problems) as f:
    todo = json.load(f)


def solve(item):
    task, prompt = item
    body = {"model": "dory2", "messages": [{"role": "system", "content": "You are a helpful assistant good at coding."}, {"role": "user", "content": f"{ASK}\n```python\n{prompt.strip()}\n```"}],
            "max_tokens": 10240, "temperature": float(temperature), "top_p": 0.95, "seed": 1}  # leak-check: ok
    if budget == 0:
        body["chat_template_kwargs"] = {"enable_thinking": False}
    elif budget > 0:
        body["reasoning_budget_tokens"] = budget
    r = urllib.request.Request(url + "/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(r, timeout=1800) as x:
            a = json.loads(x.read())
    except OSError as e:
        return {"task_id": task, "answer": "", "tokens": 0, "end": str(e)}
    c = a["choices"][0]
    return {"task_id": task, "answer": c["message"].get("content") or "", "tokens": a["usage"]["completion_tokens"], "end": c["finish_reason"]}


t = time.time()
with ThreadPoolExecutor(4) as pool:
    done = list(pool.map(solve, todo.items()))
with open(out + "/answers.json", "w") as f:
    json.dump(done, f)
with open(out + "/took.json", "w") as f:
    json.dump({"seconds": round(time.time() - t), "tokens": round(sum(d["tokens"] for d in done) / len(done)), "cut": sum(d["end"] == "length" for d in done), "errors": sum(d["end"] not in ("stop", "length") for d in done)}, f)  # leak-check: ok
