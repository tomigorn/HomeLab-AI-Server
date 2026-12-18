"""
title: ✏️ Change
description: ✏️ Change the image prompt above (say what to change)
version: 1.2.0
"""

import json
import os
import re
import urllib.request

LLAMA = os.environ.get("IMAGE_PROMPT_LLM_URL", "http://172.30.10.10:8080/v1/chat/completions")
SIZES = {"1024x1024", "1216x832", "832x1216"}
BLOCK_RE = re.compile(r"```(image|image-edit)[ \t]*\n(.*?)```", re.S)
# Icon: Noto Emoji pencil U+270F, 128 px (googlefonts/noto-emoji v2.047, Apache-2.0)
ICON = "data:image/png;base64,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"
REWRITE = (
    "You edit image prompts. Apply the user's change to the block below and answer with the whole updated block only, "
    "same format (```image with model/prompt/negative/size lines, or ```image-edit with model/instruction lines; keep the model unless the change clearly needs another one), in English, nothing else."
)

# Notes and the question in the user's language (from their latest message, as image_hint does)
TEXTS = {
    "en": {
        "not_saved": "This chat cannot be changed (not saved yet, or not yours).",
        "no_prompt": "No image prompt in this answer yet.",
        "title": "✏️ Change the image",
        "question": "What should be different?",
        "placeholder": "e.g. at night, more snow, as an oil painting",
        "rewrite_failed": "Rewriting the prompt failed. Try again.",
        "wrong_format": "The new prompt came back in a wrong format. Try again or type the change in the chat.",
        "changed": "✏️ Prompt changed. Press 🎨 Generate to make it.",
    },
    "de": {
        "not_saved": "Dieser Chat kann nicht geändert werden (noch nicht gespeichert, oder nicht deiner).",
        "no_prompt": "In dieser Antwort ist noch kein Bild-Prompt.",
        "title": "✏️ Bild ändern",
        "question": "Was soll anders sein?",
        "placeholder": "z.B. in der Nacht, mehr Schnee, als Ölbild",
        "rewrite_failed": "Der Prompt konnte nicht umgeschrieben werden. Versuch es nochmals.",
        "wrong_format": "Der neue Prompt kam im falschen Format zurück. Versuch es nochmals oder schreib die Änderung in den Chat.",
        "changed": "✏️ Prompt geändert. Drück auf 🎨 Generate, um das Bild zu machen.",
    },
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


def parse_block(text: str) -> dict | None:
    """The last ```image or ```image-edit block of an answer: prompt (or instruction), negative, size."""
    found = BLOCK_RE.findall(text or "")
    if not found:
        return None
    kind, body = found[-1]
    fields, key = {}, None
    for line in body.strip().splitlines():
        m = re.match(r"^(model|prompt|instruction|negative|size):\s*(.*)$", line.strip(), re.I)
        if m:
            key = m.group(1).lower()
            fields[key] = m.group(2).strip()
        elif key and line.strip():
            fields[key] += " " + line.strip()
    prompt = fields.get("prompt") or fields.get("instruction")
    if not prompt:
        return None
    size = fields.get("size")
    return {"kind": kind, "model": fields.get("model") or None, "prompt": prompt, "negative": fields.get("negative") or None, "size": size if size in SIZES else None}


def replace_block(text: str, new_block: str) -> str:
    found = list(BLOCK_RE.finditer(text))
    if not found:
        return text + "\n\n" + new_block
    last = found[-1]
    return text[: last.start()] + new_block.strip() + text[last.end() :]


def rewrite(model: str, block: str, change: str, email: str) -> str:
    body = {
        "model": model,
        "messages": [{"role": "system", "content": REWRITE}, {"role": "user", "content": f"{block}\n\nChange: {change}"}],
        "max_tokens": 600,
        "chat_template_kwargs": {"enable_thinking": False},
    }
    req = urllib.request.Request(
        LLAMA,
        data=json.dumps(body).encode(),
        headers={"Authorization": "Bearer " + os.environ.get("OPENAI_API_KEY", ""), "Content-Type": "application/json", "X-OpenWebUI-User-Email": email},
    )
    with urllib.request.urlopen(req, timeout=300) as r:
        return json.loads(r.read())["choices"][0]["message"]["content"]


class Action:
    icon_url = ICON

    async def action(self, body: dict, __user__: dict | None = None, __event_emitter__=None, __event_call__=None) -> dict | None:
        import asyncio

        from open_webui.models.chats import Chats
        from open_webui.models.models import Models

        async def note(kind, text):
            if __event_emitter__:
                await __event_emitter__({"type": "notification", "data": {"type": kind, "content": text}})

        chat_id, mid = (body or {}).get("chat_id") or "", (body or {}).get("id") or ""
        user = __user__ or {}
        said = [m.get("content") for m in (body or {}).get("messages") or [] if m.get("role") == "user" and isinstance(m.get("content"), str)]
        tx = TEXTS[language(said[-1] if said else "")]
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user.get("id") or "") if chat_id and user.get("id") else None
        clicked = next((m for m in (body or {}).get("messages") or [] if m.get("id") == mid), None)
        if chat is None or clicked is None or not isinstance(clicked.get("content"), str):
            await note("error", tx["not_saved"])
            return None
        found = list(BLOCK_RE.finditer(clicked["content"]))
        if not found or parse_block(clicked["content"]) is None:
            await note("warning", tx["no_prompt"])
            return None
        if __event_call__ is None:
            return None
        change = await __event_call__({"type": "input", "data": {"title": tx["title"], "message": tx["question"], "placeholder": tx["placeholder"]}})
        if not isinstance(change, str) or not change.strip():
            return None
        model = (body or {}).get("model") or ""
        m = await Models.get_model_by_id(model)
        base = (m.base_model_id if m and m.base_model_id else model) or model
        try:
            out = await asyncio.to_thread(rewrite, base, found[-1].group(0), change.strip(), user.get("email") or "")
        except Exception:
            await note("error", tx["rewrite_failed"])
            return None
        new = BLOCK_RE.search(out or "")
        if new is None or parse_block(new.group(0)) is None:
            await note("error", tx["wrong_format"])
            return None
        content = replace_block(clicked["content"], new.group(0))
        stored = ((chat.chat or {}).get("history") or {}).get("messages", {}).get(mid)
        if stored is not None:
            old = stored.get("content") or ""
            for item in stored.get("output") or []:
                if isinstance(item, dict) and item.get("type") == "message":
                    for p in item.get("content") or []:
                        if isinstance(p, dict) and isinstance(p.get("text"), str) and BLOCK_RE.search(p["text"]):
                            p["text"] = replace_block(p["text"], new.group(0))
            if isinstance(old, str):
                stored["content"] = replace_block(old, new.group(0))
            await Chats.upsert_message_to_chat_by_id_and_message_id(chat_id, mid, stored, touch=True)
        await note("success", tx["changed"])
        return {"messages": [{"id": mid, "content": content}]}
