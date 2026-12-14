"""
title: 📌 Keep
description: 📌 Keep this chat (never deleted automatically)
version: 1.1.0
"""

import re
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo

# Icon: Noto Emoji pushpin U+1F4CC, 128 px (googlefonts/noto-emoji v2.047, Apache-2.0)
ICON = "data:image/png;base64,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"

DONE_TEXT = "📌 Kept: this chat is never deleted automatically."
NOOP_TEXT = "📌 This chat is already kept. Nothing changed."
TARGET_PINNED = True

# Same text as answer_stats.py (a test keeps them equal)
WARNING_LINE = "⚠️ UNCENSORED: this chat is deleted 7 days after the last message unless you press 📌 Keep. Deleting is final."
KEPT_LINE = "📌 KEPT FOREVER: this uncensored chat will NOT be deleted automatically. Press 🗑️ Release to let it be deleted 7 days after the last message."
WARNING = "\n\n> [!CAUTION]\n> **" + WARNING_LINE + "**"
KEPT = "\n\n> [!WARNING]\n> **" + KEPT_LINE + "**"
BOX_RE = re.compile(r"\n\n> \[!(?:CAUTION|WARNING)\]\n> \*\*(?:⚠️ UNCENSORED|📌 KEPT FOREVER):[^\n]*\*\*\s*$")
STATUS_RE = re.compile(r"\n\n> \[!NOTE\]\n> \*\*(?:📌 Kept|🗑️ Released)[^\n]*\*\*\s*$")

ZURICH = ZoneInfo("Europe/Zurich")
# ai-purge-uncensored.timer runs daily at 04:17 UTC
PURGE_UTC = (4, 17)


def clock() -> datetime:
    return datetime.now(ZURICH)


def stamp(t: datetime) -> str:
    return f"{t.day} {t:%b %Y, %H:%M}"


def deletion_day(t: datetime) -> str:
    """Day of the first purge run more than 7 days after t (the press saves the chat, so it is the last activity)."""
    due = t.astimezone(timezone.utc) + timedelta(days=7)
    run = due.replace(hour=PURGE_UTC[0], minute=PURGE_UTC[1], second=0, microsecond=0)
    if run <= due:
        run += timedelta(days=1)
    run = run.astimezone(ZURICH)
    return f"{run.day} {run:%b %Y}"


def status(pinned: bool, t: datetime) -> str:
    if pinned:
        line = f"📌 Kept on {stamp(t)} — this chat will NOT be deleted automatically."
    else:
        line = f"🗑️ Released on {stamp(t)} — this chat will be deleted 7 days after the last message (on {deletion_day(t)})."
    return "\n\n> [!NOTE]\n> **" + line + "**"


def _holders(message: dict) -> list:
    """Text pieces as (dict, key); with `output` (what the page renders) only its message parts, else `content`."""
    found = []
    for item in message.get("output") or []:
        if isinstance(item, dict) and item.get("type") == "message":
            found += [(p, "text") for p in item.get("content") or [] if isinstance(p, dict) and isinstance(p.get("text"), str)]
    if isinstance(message.get("content"), str):
        found.append((message, "content"))
    return found


def shown_text(message: dict) -> str:
    """The text the page shows, as the frontend's getOutputText builds it."""
    texts = [p["text"] for item in message.get("output") or [] if isinstance(item, dict) and item.get("type") == "message" for p in item.get("content") or [] if isinstance(p, dict) and isinstance(p.get("text"), str)]
    texts = [t for t in texts if t.strip()]
    return "\n".join(texts) if texts else message.get("content") or ""


def rewrite_message(message: dict, pinned: bool, line: str | None) -> bool:
    """Drop old dated lines, swap the box to the state and append `line`; False when nothing changed."""
    box = KEPT if pinned else WARNING
    changed = False
    holders = _holders(message)
    for holder, key in holders:
        text = STATUS_RE.sub("", holder[key])
        text = BOX_RE.sub(lambda _: box, text)
        if text != holder[key]:
            holder[key], changed = text, True
    if line:
        targets = [(h, k) for h, k in holders if k == "content" or h[k].strip()]
        last_output = [(h, k) for h, k in targets if k == "text"][-1:]
        for holder, key in last_output + [(h, k) for h, k in targets if k == "content"]:
            holder[key] += line
        changed = True
    return changed


async def rewrite_chat(chat_id: str, pinned: bool, clicked: str, line: str) -> list:
    """Rewrite every assistant message of the chat through Open WebUI's own update path; returns the changed messages for the page."""
    from open_webui.models.chats import Chats

    chat = await Chats.get_chat_by_id(chat_id)
    messages = ((chat.chat or {}).get("history") or {}).get("messages") or {} if chat else {}
    done = []
    for mid, message in messages.items():
        if message.get("role") == "assistant" and rewrite_message(message, pinned, line if mid == clicked else None):
            await Chats.upsert_message_to_chat_by_id_and_message_id(chat_id, mid, message, touch=False)
            done.append({"id": mid, "content": shown_text(message)})
    return done


class Action:
    icon_url = ICON

    async def action(self, body: dict, __user__: dict | None = None, __event_emitter__=None) -> dict | None:
        from open_webui.models.chats import Chats

        async def say(kind: str, text: str) -> None:
            if __event_emitter__:
                await __event_emitter__({"type": "notification", "data": {"type": kind, "content": text}})

        chat_id = (body or {}).get("chat_id") or ""
        user_id = (__user__ or {}).get("id") or ""
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user_id) if chat_id and user_id else None
        if chat is None:
            await say("error", "This chat cannot be changed (not saved yet, or not yours).")
            return None
        if bool(chat.pinned) == TARGET_PINNED:
            await say("info", NOOP_TEXT)
            return None
        chat = await Chats.toggle_chat_pinned_by_id(chat_id)
        if chat is None:
            await say("error", "Changing the chat failed. Use the chat menu in the sidebar (Pin).")
            return None
        pinned = bool(chat.pinned)
        done = []
        try:
            done = await rewrite_chat(chat_id, pinned, (body or {}).get("id") or "", status(pinned, clock()))
        except Exception:
            pass
        await say("success", DONE_TEXT)
        # The page merges these into the shown messages and saves the chat
        return {"messages": done} if done else None
