"""
title: Code hint
description: Bigger coding tasks (an app, a project, several files, repo work, long pasted code) get a 💻 hint at the end of the answer that points to AI Code (the Qwen4 Code entry, VS Code / OpenCode, 🎯 precise mode). Detected by fixed rules on the user's message, never by the model; small code questions get no hint, nothing switches automatically. The inlet strips the hint from the history again.
version: 1.0.0
"""

import re

try:
    from pydantic import BaseModel
except ImportError:  # unit tests outside Open WebUI
    BaseModel = object

CODE_MODEL = "qwen4-code"
MANUAL = "https://wiki.holy-grail.ch/ai/coding/"
HINT = (
    "\n\n> [!TIP]\n> 💻 **This is a bigger coding task.** It goes better in AI Code: the **Qwen4 Code** entry in the model list, "
    f"or VS Code / OpenCode on your computer ([how to]({MANUAL})); 🎯 precise mode for hard tasks."
)
HINT_RE = re.compile(r"\n\n> \[!TIP\]\n> 💻 \*\*This is a bigger coding task\.\*\*[^\n]*")

BUILD = re.compile(
    r"\b(build|create|make|write|develop|code|program|implement|scaffold|set ?up|"
    r"bau\w*|erstell\w*|schreib\w*|programmier\w*|entwickl\w*|mach\w*|implementier\w*)\b"
)
THING = re.compile(
    r"\b(apps?|application|webapp|web ?app|web ?site|website|webseite|homepage|backend|frontend|full[- ]?stack|saas|"
    r"micro ?services?|bots?|plugin|extension|dashboard|shop|platform|game|spiel|anwendung|projekt|project|"
    r"(rest |web |json )?api|server|service|system)\b"
)
# things that are not always software: only with a code word somewhere in the message
VAGUE = {"shop", "platform", "game", "spiel", "projekt", "project", "api", "rest api", "web api", "json api", "server", "service", "system", "bot", "bots"}
CODE_WORDS = re.compile(
    r"\b(code|coding|programm\w*|python|javascript|typescript|java|rust|golang|c#|c\+\+|php|ruby|kotlin|swift|react|vue|svelte|angular|node|"
    r"django|flask|fastapi|spring|html|css|sql|framework|repo|git|github|frontend|backend|discord|telegram|slack)\b"
)
# small code units, or writing that only mentions an app or a website
SMALL = re.compile(
    r"\b(function|funktion|regex|regular expression|snippet|one-liner|query|abfrage|line|zeile|method|methode|"
    r"formula|formel|script|skript|command|befehl|loop|schleife|class|klasse|test|unit test|example|beispiel|"
    r"text|texte|post|email|e-mail|mail|article|artikel|description|beschreibung|slogan|tagline|logo|name|namen|ad|"
    r"review|story|poem|gedicht|song|lied|plan|list|liste|letter|brief|idea|idee)\b"
)
REPO = re.compile(
    r"\b(my|this|the|our|unser\w*|mein\w*|dies\w*) (repo|repository|codebase|code base|monorepo)\b|"
    r"\b(several|multiple|many|all the|mehrere|viele|alle) (files|dateien|modules|module|services)\b|"
    r"\b(in|across) (my|the|this|our) (project|projekt|repo)\b|\bpull request\b|\barchitecture\b|\barchitektur\b"
)
EXTRAS = re.compile(r"\b(login|log-in|anmeldung|authenti\w*|database|datenbank|user accounts?|benutzer\w*|deploy\w*|docker)\b")


def is_big_coding_task(prompt: str) -> bool:
    text = (prompt or "").lower()
    code_lines = sum(len(block.splitlines()) for block in re.findall(r"```.*?```", text, re.S))
    if code_lines > 200 or text.count("```") >= 6:
        return True
    if REPO.search(text):
        return True
    for verb in BUILD.finditer(text):
        window = " ".join(text[verb.end():].split()[:7])
        thing = THING.search(window)
        if not thing:
            continue
        small = SMALL.search(window[: thing.start()])
        if small and not EXTRAS.search(text):
            continue
        if thing.group(0) in VAGUE and not (EXTRAS.search(text) or CODE_WORDS.search(text)):
            continue
        return True
    return False


def _last_user_text(messages: list) -> str:
    for m in reversed(messages or []):
        if m.get("role") == "user":
            c = m.get("content")
            if isinstance(c, list):
                return " ".join(p.get("text", "") for p in c if isinstance(p, dict))
            return c or ""
    return ""


def _texts(message: dict) -> list:
    found = []
    if isinstance(message.get("content"), str):
        found.append((message, "content"))
    for item in message.get("output") or []:
        if isinstance(item, dict) and item.get("type") == "message":
            found += [(p, "text") for p in item.get("content") or [] if isinstance(p, dict) and isinstance(p.get("text"), str)]
    return found


class Filter:
    class Valves(BaseModel):
        # before answer_stats (priority 0): the hint sits above the speed line, whose strip pattern is anchored at the end
        priority: int = -1

    def __init__(self):
        self.valves = self.Valves()

    async def inlet(self, body: dict, **kwargs) -> dict:
        for m in body.get("messages") or []:
            if m.get("role") == "assistant":
                for holder, key in _texts(m):
                    holder[key] = HINT_RE.sub("", holder[key])
        return body

    async def outlet(self, body: dict, **kwargs) -> dict:
        messages = body.get("messages") or []
        if len(messages) < 2 or messages[-1].get("role") != "assistant":
            return body
        last = messages[-1]
        if CODE_MODEL in (body.get("model"), last.get("model")) or not is_big_coding_task(_last_user_text(messages[:-1])):
            return body
        texts = _texts(last)
        for holder, key in texts[:1] + [t for t in texts[1:] if t[0] is not last]:
            if "💻 **This is a bigger coding task.**" not in holder[key]:
                holder[key] = holder[key] + HINT
        return body
