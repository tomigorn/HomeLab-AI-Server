"""
title: Answer stats
description: One readable speed line at the bottom of each answer (tok/s, tokens, prompt speed, draft acceptance, cache) from llama.cpp timings. Answers from the uncensored model also get a box: red (deleted after 7 days) or amber (kept forever), matching the chat's pinned state. The inlet strips all of it (and the dated Keep/Release lines) from the chat history again, so the model never sees them.
version: 1.8.0
"""

import re
import time

now = time.monotonic
# message id -> inlet time; the outlet turns it into the wall time the user waited (queue and model switch included)
STARTED: dict[str, float] = {}

FOOTER_START = "\n\n---\n*"
FOOTER_END = "*"
FOOTER = re.compile(r"\n\n---\n\*(?:⏱|⚡) [^\n]*\*\s*$")


UNCENSORED_MODEL = "qwen4-35b-a3b-uncensored"
# Presets on the uncensored weights follow the same 7-day rule (functions/image_setup.py, purge --model)
UNCENSORED_MODELS = (UNCENSORED_MODEL, "image-uncensored")
# A short line under these (assistant.py): time, picture model and time, speed
SHORT_MODELS = ("assistant", "qwen4-35b-a3b-uncensored", "image-uncensored")
WARNING_LINE = "⚠️ UNCENSORED: deleted in 7 days unless 📌 Keep"
KEPT_LINE = "📌 KEPT FOREVER: not deleted · 🗑️ Release undoes it"
WARNING = "\n\n> [!CAUTION]\n> **" + WARNING_LINE + "**"
KEPT = "\n\n> [!WARNING]\n> **" + KEPT_LINE + "**"
WARNING_RE = re.compile(r"\n\n> \[!(?:CAUTION|WARNING)\]\n> \*\*(?:⚠️ UNCENSORED|📌 KEPT FOREVER):[^\n]*\*\*\s*$")
# Dated line the 📌 Keep and 🗑️ Release buttons add under the box (same pattern in keep_chat.py and release_chat.py)
STATUS_RE = re.compile(r"\n\n> \[!NOTE\]\n> \*\*(?:📌 Kept|🗑️ Released)[^\n]*\*\*\s*$")


async def is_pinned(metadata) -> bool:
    chat_id = (metadata or {}).get("chat_id") or ""
    if not chat_id or chat_id.startswith("local:"):
        return False
    try:
        from open_webui.models.chats import Chats

        chat = await Chats.get_chat_by_id(chat_id)
        return bool(chat and chat.pinned)
    except Exception:
        return False


def strip_footer(text: str) -> str:
    return LAW_RE.sub("", FOOTER.sub("", WARNING_RE.sub("", STATUS_RE.sub("", text))))


def _n(value) -> str:
    return f"{int(value):,}"


def format_stats(usage, wall: float | None = None) -> str | None:
    if not isinstance(usage, dict) or "predicted_per_second" not in usage:
        return None
    work = (usage.get("prompt_ms", 0) + usage.get("predicted_ms", 0)) / 1000
    total = f"⏱ {(wall if wall is not None else work):.1f} s total"
    if wall is not None and wall - work > 1:
        total += f" (waited {wall - work:.1f} s)"
    parts = [
        total,
        f"⚡ {usage['predicted_per_second']:.1f} tok/s",
        f"{_n(usage.get('predicted_n', 0))} tokens in {usage.get('predicted_ms', 0) / 1000:.1f} s",
    ]
    if usage.get("prompt_n"):
        parts.append(
            f"prompt {_n(usage['prompt_n'])} tokens at {_n(round(usage.get('prompt_per_second', 0)))} tok/s"
            f" ({usage.get('prompt_ms', 0) / 1000:.1f} s)"
        )
    if usage.get("draft_n"):
        parts.append(f"draft {round(100 * usage.get('draft_n_accepted', 0) / usage['draft_n'])} % accepted")
    if "cache_n" in usage:
        parts.append(f"cache {_n(usage['cache_n'])}")
    return " · ".join(parts)


def _text_parts(message: dict) -> list:
    """Assistant text pieces as (dict, key): string content, list content parts, and message items of `output` (what the web UI renders)."""
    found = []
    if isinstance(message.get("content"), str):
        found.append((message, "content"))
    elif isinstance(message.get("content"), list):
        found += [(p, "text") for p in message["content"] if isinstance(p, dict) and isinstance(p.get("text"), str)]
    for item in message.get("output") or []:
        if isinstance(item, dict) and item.get("type") == "message":
            found += [(p, "text") for p in item.get("content") or [] if isinstance(p, dict) and isinstance(p.get("text"), str)]
    return found


def _key(metadata) -> str | None:
    metadata = metadata or {}
    return metadata.get("message_id") or metadata.get("chat_id")


def pictures_made(key) -> list:
    """What the picture tool noted for this answer: [(model, seconds)]."""
    import sys

    return getattr(sys.modules.get("tool_picture"), "MADE", {}).get(key) or []


LAW_START = "\n\n---\n**⚖️ "
LAW_RE = re.compile(r"\n\n---\n\*\*⚖️ .*\Z", re.S)
NOT_OFFICIAL = {"federal": "Dies ist keine amtliche Veröffentlichung. Massgebend ist allein die Veröffentlichung durch die Bundeskanzlei.", "": "Dies ist keine amtliche Veröffentlichung. Massgebend ist die amtliche Sammlung (Link)."}
ARTICLE_RE = re.compile(r"(?:Art(?:\.|ikel|icle|icolo)?|§)\s*(\d+\s?(?:bis|ter|quater|[a-z](?![a-zäöü]))?)", re.I)


def law_read(key) -> list:
    """What the law tool read for this answer: [(law, article)]."""
    import sys

    return getattr(sys.modules.get("tool_law"), "READ", {}).get(key) or []


def _bare(label: str) -> str:
    m = ARTICLE_RE.search(label)
    return re.sub(r"\s", "", m.group(1)).lower() if m else ""


def law_block(answer: str, read: list) -> str:
    """The official text of the articles the answer names, word for word, set apart (Art. 49 PublV); then the articles it names without having read them."""
    if not read:
        return ""
    named = {re.sub(r"\s", "", n).lower() for n in ARTICLE_RE.findall(answer)}
    seen, shown = set(), []
    for law, a in read:
        k = (law.get("number"), law.get("place"), a["label"])
        if _bare(a["label"]) in named and k not in seen:
            seen.add(k)
            shown.append((law, a))
    missing = sorted(named - {_bare(a["label"]) for _, a in read})
    out = ""
    if shown:
        parts = []
        for law, a in shown[:5]:
            short = min([p.strip() for p in (law.get("short") or "").split(",") if p.strip()] or [law.get("title") or ""], key=len)
            level = "Bund" if law["level"] == "federal" else ("Kanton " + law["place"] if law["level"] == "canton" else law["place"])
            head = f"> **{a['label']} {short}** · {level} · Stand {law['since']} · [Quelle]({law['url']})"
            parts.append(head + "\n>\n" + "\n".join(f"> {line}  " for line in a["text"].split("\n")) + ("\n> […] ganzer Text: Quelle" if a.get("cut") else ""))
        out = LAW_START + "Gesetzestext im Wortlaut**\n\n" + "\n\n".join(parts) + "\n\n*" + NOT_OFFICIAL["federal" if any(l["level"] == "federal" for l, _ in shown) else ""] + "*"
    if missing:
        note = "⚠️ Genannt, aber nicht nachgelesen: " + ", ".join(f"Art./§ {m}" for m in missing[:8]) + ". Bitte selbst prüfen."
        out = out + "\n\n" + note if out else LAW_START + "**" + note
    return out


def short_stats(usage: dict | None, wall: float | None, pictures: list) -> str:
    speed = usage.get("predicted_per_second") if isinstance(usage, dict) else None
    parts = [f"⏱ {wall:.0f} s"] if wall is not None else []
    parts += [f"🎨 {model} {seconds:.0f} s" for model, seconds in pictures]
    if speed:
        parts.append(f"⚡ {speed:.0f} tok/s")
    return " · ".join(parts) if parts and parts[0][0] in "⏱⚡" else ""


class Filter:
    async def inlet(self, body: dict, __metadata__: dict | None = None, **kwargs) -> dict:
        key = _key(__metadata__)
        if key:
            t = now()
            for k in [k for k, v in STARTED.items() if t - v > 3600]:
                del STARTED[k]
            STARTED[key] = t
        for m in body.get("messages") or []:
            if m.get("role") == "assistant":
                for holder, key in _text_parts(m):
                    holder[key] = strip_footer(holder[key])
        return body

    async def outlet(self, body: dict, __metadata__: dict | None = None, **kwargs) -> dict:
        started = STARTED.pop(_key(__metadata__), None)
        wall = now() - started if started is not None else None
        messages = body.get("messages") or []
        last = messages[-1] if messages else {}
        usage = last.get("usage") or (last.get("info") or {}).get("usage")
        footer = ""
        if any(m in SHORT_MODELS for m in (body.get("model"), last.get("model"))):
            line = short_stats(usage, wall, pictures_made(_key(__metadata__)))
        else:
            line = format_stats(usage, wall)
        if line:
            footer = FOOTER_START + line + FOOTER_END
        if any(m in UNCENSORED_MODELS for m in (body.get("model"), last.get("model"))):
            footer += KEPT if await is_pinned(__metadata__) else WARNING
        said = last["content"] if isinstance(last.get("content"), str) else "\n".join(p.get("text") or "" for i in last.get("output") or [] if isinstance(i, dict) and i.get("type") == "message" for p in i.get("content") or [] if isinstance(p, dict))
        footer = law_block(re.sub(r"<details.*?</details>", "", strip_footer(said), flags=re.S), law_read(_key(__metadata__))) + footer
        if not footer:
            return body
        if isinstance(last.get("content"), str):
            last["content"] = strip_footer(last["content"]) + footer
        output_texts = [
            p
            for item in last.get("output") or []
            if isinstance(item, dict) and item.get("type") == "message"
            for p in item.get("content") or []
            if isinstance(p, dict) and isinstance(p.get("text"), str)
        ]
        if output_texts:
            output_texts[-1]["text"] = strip_footer(output_texts[-1]["text"]) + footer
        return body
