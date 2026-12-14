"""
title: 🗑️ Release
description: 🗑️ Release: delete 7 days after the last message
version: 1.1.0
"""

import re
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo

# Icon: Noto Emoji wastebasket U+1F5D1, 128 px (googlefonts/noto-emoji v2.047, Apache-2.0)
ICON = "data:image/png;base64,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"

DONE_TEXT = "🗑️ Released: this chat is deleted 7 days after its last message (not deleted now)."
NOOP_TEXT = "🗑️ This chat is not kept, so it is already deleted 7 days after its last message. Nothing changed."
TARGET_PINNED = False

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
