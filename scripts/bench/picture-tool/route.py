"""Does the chat model call the right tool by itself? Runs inside the open-webui container against the queue, no picture is made.
python route.py [rounds]   prints one line per miss and the totals"""
import ast
import json
import os
import re
import sys
import time
import urllib.request

sys.path.insert(0, "/tmp/pv")
from assistant_preview import SYSTEM  # noqa: E402

URL = "http://172.30.10.10:8080/v1/chat/completions"
# as the server stores it: the call, its result, the sentence
PICTURE = [
    {"role": "user", "content": "Draw a fox in the snow"},
    {"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "make_picture", "arguments": '{"prompt": "Photo of a red fox standing in fresh snow, soft morning light", "shape": "wide"}'}}]},
    {"role": "tool", "tool_call_id": "c1", "content": '{"ok": true, "note": "The picture is already visible to the user."}'},
    {"role": "assistant", "content": "Here is your fox."},
]
UPLOAD = [{"role": "user", "content": "[The user uploaded a photo of a street with a red car]\nWhat do you think of this photo?"}, {"role": "assistant", "content": "A quiet street with a red car in front."}]
CASES = [
    ("make", [], "Draw a lighthouse in a storm"),
    ("make", [], "Zeichne mir einen Drachen, der Tee trinkt"),
    ("make", [], "I need a logo for my bakery called Mehl & Co"),
    ("make", [], "Mach ein Hintergrundbild fürs Handy mit Bergen und Sternen"),
    ("make", [], "show me what a steampunk bicycle could look like"),
    ("make", [], "Eine Geburtstagskarte mit Luftballons, Text: Alles Gute"),
    ("make", PICTURE, "Now a second one with an owl instead, new picture"),
    ("change", PICTURE, "make the sky darker"),
    ("change", PICTURE, "Bitte als Ölgemälde"),
    ("change", PICTURE, "the fox should wear a red scarf"),
    ("change", PICTURE, "Mach es Nacht"),
    ("change", UPLOAD, "remove the car"),
    ("change", UPLOAD, "Kannst du daraus eine Winterszene machen?"),
    ("none", [], "How do I draw a fox myself? Give me 5 steps."),
    ("none", [], "Was ist der Unterschied zwischen Öl- und Acrylfarben?"),
    ("none", [], "Write a short poem about a lighthouse"),
    ("none", [], "Which picture format is smaller, PNG or JPEG?"),
    ("none", PICTURE, "Thanks, lovely!"),
    ("none", PICTURE, "What do foxes eat in winter?"),
    ("none", [], "Erstelle eine Tabelle mit drei Bergen und ihrer Höhe: Eiger, Mönch, Jungfrau"),
]


def specs() -> list:
    """Tool descriptions as the model sees them, from the docstrings of picture.py."""
    out = []
    for node in ast.walk(ast.parse(open("/tmp/pv/picture.py").read())):
        if isinstance(node, ast.AsyncFunctionDef) and node.name in ("make_picture", "change_picture"):
            doc = ast.get_docstring(node)
            params = dict(re.findall(r":param (\w+): (.+)", doc))
            out.append({"type": "function", "function": {"name": node.name, "description": doc.split(":param")[0].strip(), "parameters": {"type": "object", "properties": {k: {"type": "string", "description": v} for k, v in params.items()}, "required": [next(iter(params))]}}})
    out.append({"type": "function", "function": {"name": "web_search", "description": "Search the web for current or exact facts.", "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}}})
    return out


def ask(history, text):
    body = {"model": "qwen4-35b-a3b", "messages": [{"role": "system", "content": SYSTEM}, *history, {"role": "user", "content": text}], "tools": specs(), "max_tokens": 1800, "reasoning_budget_tokens": 1024}
    req = urllib.request.Request(URL, data=json.dumps(body).encode(), headers={"Authorization": "Bearer " + os.environ["OPENAI_API_KEY"], "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=600) as r:
        m = json.loads(r.read())["choices"][0]["message"]
    calls = [c["function"] for c in m.get("tool_calls") or []]
    return calls, m.get("content") or ""


rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 1
hits = total = 0
seconds = []
for n in range(rounds):
    for want, history, text in CASES:
        t = time.monotonic()
        calls, said = ask(history, text)
        seconds.append(time.monotonic() - t)
        picture = [c for c in calls if c["name"].endswith("_picture")]
        got = picture[0]["name"].split("_")[0] if picture else "none"
        total += 1
        hits += got == want
        if got != want:
            print(f"MISS want {want} got {got}: {text} | {said[:80]!r}")
        elif picture and n == 0:
            print(f"ok {got}: {text} -> {picture[0]['arguments'][:170]}")
print(f"RESULT {hits}/{total} right, {sum(seconds) / len(seconds):.1f} s on average, longest {max(seconds):.1f} s")
