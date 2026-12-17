"""
title: 🎨 Generate
description: 🎨 Make the image from the prompt above (local, the chat AI pauses meanwhile)
version: 1.1.0
"""

import json
import os
import re
import urllib.request

# Image gate in Docker/Llama-Queue: the hard block runs there for every ComfyUI job; this check adds the chat's own messages
GATE = os.environ.get("IMAGE_GATE_URL", "http://172.30.10.10:8188")
SIZES = {"1024x1024", "1216x832", "832x1216"}
BLOCK_RE = re.compile(r"```(image|image-edit)[ \t]*\n(.*?)```", re.S)
WAIT_TEXT = "🎨 Making the image: the chat AI pauses meanwhile (about 10–60 s, longer when others are chatting)…"


def parse_block(text: str) -> dict | None:
    """The last ```image or ```image-edit block of an answer: prompt (or instruction), negative, size."""
    found = BLOCK_RE.findall(text or "")
    if not found:
        return None
    kind, body = found[-1]
    fields, key = {}, None
    for line in body.strip().splitlines():
        m = re.match(r"^(prompt|instruction|negative|size):\s*(.*)$", line.strip(), re.I)
        if m:
            key = m.group(1).lower()
            fields[key] = m.group(2).strip()
        elif key and line.strip():
            fields[key] += " " + line.strip()
    prompt = fields.get("prompt") or fields.get("instruction")
    if not prompt:
        return None
    size = fields.get("size")
    return {"kind": kind, "prompt": prompt, "negative": fields.get("negative") or None, "size": size if size in SIZES else None}


def _text_of(content) -> str:
    if isinstance(content, str):
        return content
    return " ".join(p.get("text", "") for p in content or [] if isinstance(p, dict) and p.get("type") == "text")


def stored_branch(history: dict, mid: str) -> list:
    """The saved messages from the chat's start to `mid` (parent links), so the check sees what was really said, not the page's copy."""
    msgs = (history or {}).get("messages") or {}
    out, seen, cur = [], set(), mid
    while cur and cur in msgs and cur not in seen:
        seen.add(cur)
        out.append(msgs[cur])
        cur = msgs[cur].get("parentId")
    return out[::-1]


def user_texts(messages: list) -> list:
    return [t for t in (_text_of(m.get("content")) for m in messages or [] if m.get("role") == "user") if t.strip()]


def latest_image(messages: list) -> str | None:
    """The newest image the user uploaded in this chat (file URL or data URL)."""
    for m in reversed(messages or []):
        if m.get("role") != "user":
            continue
        content = m.get("content")
        if isinstance(content, list):
            for p in reversed(content):
                if isinstance(p, dict) and p.get("type") == "image_url":
                    url = (p.get("image_url") or {}).get("url")
                    if url:
                        return url
        for f in reversed(m.get("files") or []):
            if isinstance(f, dict) and f.get("type") == "image" and f.get("url"):
                return f["url"]
    return None


def append_shown(message: dict, added: str) -> None:
    """Appends to `content` and to the last text part of `output` (what the page renders when it exists)."""
    parts = [p for item in message.get("output") or [] if isinstance(item, dict) and item.get("type") == "message" for p in item.get("content") or [] if isinstance(p, dict) and isinstance(p.get("text"), str) and p["text"].strip()]
    if parts:
        parts[-1]["text"] += added
    if isinstance(message.get("content"), str):
        message["content"] += added


def image_markdown(url: str) -> str:
    return f"\n\n![🎨 image]({url})"


def refusal_markdown(text: str) -> str:
    return "\n\n> [!CAUTION]\n> **" + text + "**"


def gate_check(texts: list, edit: bool, negative: list | None = None) -> dict:
    req = urllib.request.Request(
        GATE + "/image/check",
        data=json.dumps({"texts": texts, "negative": negative or [], "edit": edit}).encode(),
        headers={"Authorization": "Bearer " + os.environ.get("OPENAI_API_KEY", ""), "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=10) as r:
        return json.loads(r.read())


class Action:
    async def action(self, body: dict, __user__: dict | None = None, __event_emitter__=None, __request__=None) -> dict | None:
        import asyncio

        from open_webui.models.chats import Chats
        from open_webui.models.users import Users
        from open_webui.routers.images import CreateImageForm, EditImageForm, image_edits, image_generations

        async def emit(kind, data):
            if __event_emitter__:
                await __event_emitter__({"type": kind, "data": data})

        chat_id, mid = (body or {}).get("chat_id") or "", (body or {}).get("id") or ""
        user_id = (__user__ or {}).get("id") or ""
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user_id) if chat_id and user_id else None
        branch = stored_branch(((chat.chat or {}).get("history") or {}) if chat else {}, mid)
        stored = branch[-1] if branch else None
        if chat is None or stored is None:
            await emit("notification", {"type": "error", "content": "This chat cannot be changed (not saved yet, or not yours)."})
            return None
        base = _text_of(stored.get("content"))
        block = parse_block(base)
        if block is None:
            await emit("notification", {"type": "warning", "content": "No image prompt in this answer yet. Describe the image first."})
            return None
        edit = block["kind"] == "image-edit"
        source = latest_image(branch) if edit else None
        if edit and source is None:
            await emit("notification", {"type": "warning", "content": "Upload the photo to change first (📎), then ask again."})
            return None

        content = base
        try:
            verdict = await asyncio.to_thread(gate_check, user_texts(branch) + [block["prompt"]], edit, [block["negative"]] if block["negative"] else [])
        except Exception:
            await emit("notification", {"type": "error", "content": "The image service is not answering; nothing was made."})
            return None
        if verdict.get("block"):
            content += refusal_markdown(verdict.get("message") or "Refused.")
        else:
            await emit("status", {"description": WAIT_TEXT, "done": False})
            user = await Users.get_user_by_id(user_id)
            meta = {"chat_id": chat_id, "message_id": mid}
            try:
                if edit:
                    files = await image_edits(__request__, EditImageForm(image=source, prompt=block["prompt"]), metadata=meta, user=user)
                else:
                    form = CreateImageForm(prompt=block["prompt"], negative_prompt=block["negative"], size=block["size"] or "1024x1024", n=1)
                    files = await image_generations(__request__, form, metadata=meta, user=user)
            except Exception as e:
                refused = "image_refused" in str(e) or "403" in str(e)
                await emit("status", {"description": "🎨 Refused" if refused else "🎨 The image failed", "done": True})
                await emit("notification", {"type": "error", "content": "Refused by the image filter." if refused else "Making the image failed. Try again in a minute."})
                return None
            await emit("status", {"description": "🎨 Image ready", "done": True})
            if not files:
                await emit("notification", {"type": "error", "content": "The image model returned nothing. Try again."})
                return None
            for f in files:
                content += image_markdown(f["url"])
        append_shown(stored, content[len(base):])
        await Chats.upsert_message_to_chat_by_id_and_message_id(chat_id, mid, stored, touch=True)
        # The page merges this into the shown message and saves the chat (as keep_chat does)
        return {"messages": [{"id": mid, "content": content}]}
