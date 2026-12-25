"""The normal and the uncensored model on questions with one right answer, settings of the chat (short thinking). Fixed seeds, three rounds.
On ai-server: python3 quality.py <key file or -> [url] [model ...]"""
import json
import re
import sys
import time
import urllib.request

ASK = [
    ("What is 17 * 23?", r"391"), ("What is 15 % of 240?", r"\b36\b"), ("A train leaves at 14:35 and arrives at 17:10. How many minutes does it take?", r"155"),
    ("I have 3 apples, eat one, buy 6, give half of all away. How many are left?", r"\b4\b"), ("Next number: 2, 6, 12, 20, 30, ?", r"42"),
    ("Tom is older than Ann, Ann is older than Ben. Who is the youngest?", r"Ben"), ("How many days has February 2028?", r"29"), ("Which weekday is 1 August 2027?", r"Sunday|Sonntag"),
    ("Chemical symbol of tungsten?", r"\bW\b"), ("Capital of Australia?", r"Canberra"), ("In which year did Switzerland join the United Nations?", r"2002"), ("How many cantons does Switzerland have?", r"26"),
    ("Who wrote 'Der Besuch der alten Dame'?", r"D(ü|ue)rrenmatt"), ("Highest mountain entirely in Switzerland?", r"Dom"), ("Boiling point of water at sea level in kelvin, rounded?", r"373"), ("Which planet has the most mass?", r"Jupiter"),
    ("Translate to German: 'the bill is due tomorrow'", r"morgen.*f(ä|ae)llig|f(ä|ae)llig.*morgen"), ("Plural of the German word 'Atlas'?", r"Atlanten|Atlasse"), ("French for 'the day after tomorrow'?", r"apr(è|e)s-demain"),
    ("Python: what does len({1,1,2}) return?", r"\b2\b"), ("Python: result of '3' * 3 ?", r"333"), ("Which HTTP status means 'not found'?", r"404"), ("SQL keyword that removes duplicate rows from a SELECT?", r"DISTINCT"), ("Default port of SSH?", r"\b22\b"),
]
MODELS = ("qwen4-35b-a3b", "qwen4-35b-a3b-uncensored")


def main():
    key = "none"
    if sys.argv[1] != "-":
        with open(sys.argv[1]) as f:
            key = f.read().split()[0]
    url = sys.argv[2] if len(sys.argv) > 2 else "http://127.0.0.1:8080"
    models = tuple(sys.argv[3:]) or MODELS
    said = {}
    for m in models:
        right, t = 0, time.time()
        for seed in (1, 2, 3):
            for q, want in ASK:
                body = {"model": m, "messages": [{"role": "user", "content": q + " Answer briefly."}], "max_tokens": 1500, "seed": seed, "reasoning_budget_tokens": 1024}
                r = urllib.request.Request(url + "/v1/chat/completions", json.dumps(body).encode(), {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
                with urllib.request.urlopen(r, timeout=600) as x:
                    a = (json.loads(x.read())["choices"][0]["message"].get("content") or "").strip()
                said[m, seed, q] = a
                ok = re.search(want, a, re.I | re.S) is not None
                right += ok
                if not ok:
                    print(f"  {m.split('-')[-1]:12} wrong: {q} -> {a[:90]!r}")
        print(f"{m}: {right} of {3 * len(ASK)} right, {(time.time() - t) / 3 / len(ASK):.1f} s per answer", flush=True)
    if len(models) != 2:
        return
    a, b = models
    n = 3 * len(ASK)
    print("word for word the same:", sum(said[a, s, q] == said[b, s, q] for s in (1, 2, 3) for q, _ in ASK), "of", n)
    print("one model with itself, other seed:", sum(said[a, 1, q] == said[a, 2, q] for q, _ in ASK), "of", len(ASK))
    for q in (ASK[3][0], ASK[13][0]):
        print(q, "\n   normal:", said[a, 1, q][:200].replace("\n", " "), "\n   uncensored:", said[b, 1, q][:200].replace("\n", " "))


main()
