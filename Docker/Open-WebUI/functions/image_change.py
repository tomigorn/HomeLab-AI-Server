"""
title: ✏️ Change
description: ✏️ Change the image prompt above (say what to change)
version: 1.0.0
"""

import json
import os
import re
import urllib.request

LLAMA = os.environ.get("IMAGE_PROMPT_LLM_URL", "http://172.30.10.10:8080/v1/chat/completions")
SIZES = {"1024x1024", "1216x832", "832x1216"}
BLOCK_RE = re.compile(r"```(image|image-edit)[ \t]*\n(.*?)```", re.S)
REWRITE = (
    "You edit image prompts. Apply the user's change to the block below and answer with the whole updated block only, "
    "same format (```image with prompt/negative/size lines, or ```image-edit with an instruction line), in English, nothing else."
)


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
    async def action(self, body: dict, __user__: dict | None = None, __event_emitter__=None, __event_call__=None) -> dict | None:
        import asyncio

        from open_webui.models.chats import Chats
        from open_webui.models.models import Models

        async def note(kind, text):
            if __event_emitter__:
                await __event_emitter__({"type": "notification", "data": {"type": kind, "content": text}})

        chat_id, mid = (body or {}).get("chat_id") or "", (body or {}).get("id") or ""
        user = __user__ or {}
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user.get("id") or "") if chat_id and user.get("id") else None
        clicked = next((m for m in (body or {}).get("messages") or [] if m.get("id") == mid), None)
        if chat is None or clicked is None or not isinstance(clicked.get("content"), str):
            await note("error", "This chat cannot be changed (not saved yet, or not yours).")
            return None
        found = list(BLOCK_RE.finditer(clicked["content"]))
        if not found or parse_block(clicked["content"]) is None:
            await note("warning", "No image prompt in this answer yet.")
            return None
        if __event_call__ is None:
            return None
        change = await __event_call__({"type": "input", "data": {"title": "✏️ Change the image", "message": "What should be different?", "placeholder": "e.g. at night, more snow, as an oil painting"}})
        if not isinstance(change, str) or not change.strip():
            return None
        model = (body or {}).get("model") or ""
        m = await Models.get_model_by_id(model)
        base = (m.base_model_id if m and m.base_model_id else model) or model
        try:
            out = await asyncio.to_thread(rewrite, base, found[-1].group(0), change.strip(), user.get("email") or "")
        except Exception:
            await note("error", "Rewriting the prompt failed. Try again.")
            return None
        new = BLOCK_RE.search(out or "")
        if new is None or parse_block(new.group(0)) is None:
            await note("error", "The new prompt came back in a wrong format. Try again or type the change in the chat.")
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
        await note("success", "✏️ Prompt changed. Press 🎨 Generate to make it.")
        return {"messages": [{"id": mid, "content": content}]}
