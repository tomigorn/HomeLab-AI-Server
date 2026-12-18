"""
title: Image hint
description: The closing line under an image prompt (🎨 Generate / ✏️ Change) comes from code in the user's language (English or German, from their message), never from the model: whatever the model wrote after the last image block is replaced; a block left open is closed. Only on the image presets (filterIds).
version: 1.0.0
"""

import re

try:
    from pydantic import BaseModel
except ImportError:  # unit tests outside Open WebUI
    BaseModel = object

BLOCK_RE = re.compile(r"```(image|image-edit)[ \t]*\n(.*?)```", re.S)
# a block the model left open at the end of its answer
OPEN_RE = re.compile(r"```(image|image-edit)[ \t]*\n(?:(?!```).)*$", re.S)
HINTS = {
    "en": "Press 🎨 Generate below, or ✏️ Change to adjust.",
    "de": "Drück unten auf 🎨 Generate, oder auf ✏️ Change zum Anpassen.",
}
GERMAN = re.compile(
    r"\b(ich|du|ein|eine|einen|einem|einer|der|die|das|dem|den|und|mit|mach|mache|bitte|bild|foto|zeichne|erstelle|im|auf|nicht|ist|wie|von|vom|zum|zur|für|über|unter|nacht|kein|keine)\b"
)
ENGLISH = re.compile(r"\b(i|you|a|an|the|and|with|make|please|picture|image|photo|draw|create|in|on|not|is|how|of|for|at|night|no)\b")


def language(text: str) -> str:
    """'de' when the text reads as German, else 'en' (the UI language lives in the browser only)."""
    t = (text or "").lower()
    de = len(GERMAN.findall(t)) + 2 * len(re.findall(r"[äöüß]", t))
    return "de" if de > len(ENGLISH.findall(t)) else "en"


def _last_user_text(messages: list) -> str:
    for m in reversed(messages or []):
        if m.get("role") == "user":
            c = m.get("content")
            if isinstance(c, list):
                return " ".join(p.get("text", "") for p in c if isinstance(p, dict))
            return c or ""
    return ""


def with_hint(text: str, lang: str) -> str:
    if OPEN_RE.search(text or ""):
        text = text.rstrip() + "\n```"
    found = list(BLOCK_RE.finditer(text or ""))
    if not found:
        return text
    return text[: found[-1].end()] + "\n\n" + HINTS[lang]


class Filter:
    class Valves(BaseModel):
        # first of the outlets: it cuts what follows the block, so code_hint (-1) and the speed line of answer_stats (0) come after it
        priority: int = -2

    def __init__(self):
        self.valves = self.Valves()

    async def outlet(self, body: dict, **kwargs) -> dict:
        messages = body.get("messages") or []
        if not messages or messages[-1].get("role") != "assistant":
            return body
        last = messages[-1]
        lang = language(_last_user_text(messages[:-1]))
        if isinstance(last.get("content"), str):
            last["content"] = with_hint(last["content"], lang)
        for item in last.get("output") or []:
            if isinstance(item, dict) and item.get("type") == "message":
                for p in item.get("content") or []:
                    if isinstance(p, dict) and isinstance(p.get("text"), str):
                        p["text"] = with_hint(p["text"], lang)
        return body
