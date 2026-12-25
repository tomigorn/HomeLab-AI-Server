"""Reading and writing speed of the running Dory server: python3 speed.py <url> <loops>"""
import json
import subprocess
import sys
import urllib.request

url, loops = sys.argv[1:]
with open("/home/ai/bench/aider/src/aider/models.py") as f:
    code = f.read()[:36000]


def ask(text, most):
    body = {"model": "dory2", "messages": [{"role": "user", "content": text}], "max_tokens": most, "cache_prompt": False}
    r = urllib.request.Request(url + "/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(r, timeout=900) as x:
        return json.loads(x.read())


ask("Say hello.", 20)
for name, text in (("long", "Explain what this Python module does.\n\n" + code), ("short", "Write a Python function that returns the n-th prime, with tests.")):
    t = ask(text, 400)["timings"]
    print(f"loops {loops} {name}: reads {t['prompt_n']} tokens at {t['prompt_per_second']:.0f}/s, writes {t['predicted_n']} at {t['predicted_per_second']:.1f}/s", flush=True)
print("memory on the card:", subprocess.run(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader"], capture_output=True, text=True).stdout.strip())
