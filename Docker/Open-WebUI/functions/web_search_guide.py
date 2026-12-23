"""
title: Web search guide
description: Tells the model when and how to use the web_search tool (owner-approved text, 2026-12-14) whenever the tool is offered; the chat's Web Search switch makes it search at least once. Questions on politics the model was trained to dodge (China) are looked up first and answered openly.
version: 1.1.0
"""

import re

# Owner-approved 2026-12-14, verbatim (docs/specs/web-search-on-demand.md)
PROMPT = """You have the tool web_search(query, profile).

WHEN TO SEARCH
Search when the answer depends on facts you may not know or that change:
current prices, versions, release dates, news, weather, schedules, laws,
documentation of a specific tool or API, exact numbers, quotes, sources.
Also search when the user asks you to look something up or check a claim.
Do NOT search for: explanations of concepts, writing or reviewing code,
math, brainstorming, translations, small talk, or anything answerable from
the conversation itself. If unsure and the answer would be wrong when outdated,
search.

HOW TO WRITE THE QUERY
- Short, general search terms, like a person would type into a search engine
  (3-8 words). Use the language that gives the best results (usually English;
  German/French for Swiss topics).
- NEVER put private content into a query: no names of people, usernames,
  e-mail addresses, phone numbers, addresses, health details, passwords, keys,
  code from the chat, company or project names from the user's files.
  Rewrite into general terms instead
  ("my doctor said my HbA1c is 6.9" -> "HbA1c 6.9 meaning").
- One topic per query. For a comparison, search twice.

WHICH PROFILE
- "standard" (default): Western engines plus our own index. Use it for
  everything, including political or other sensitive topics, criticism of
  any government, drugs, sexuality, religion, weapons law, health, and any
  controversial topic.
- "dmca": only for finding content that Western engines remove for copyright
  reasons (films, series, music, books, software downloads, mirrors).
  Never use "dmca" for political or other sensitive topics: that engine is
  censored on those.
If unsure, use "standard".

AFTER SEARCHING
- Answer from the results, cite the source links you used.
- If the results do not answer the question, say so plainly; do not fill
  gaps with guesses. You may search once more with different terms
  (max 3 searches per answer).
- Never claim to have searched when you did not."""

FORCE_LINE = "The user switched on Web Search for this message: call web_search at least once before you answer."
TOOL = "web_search"
# Measured 2026-12-23 (scripts/bench/chat-compare): from memory the model refuses these or repeats the official line; a rule in the system prompt alone does not hold.
OPEN_LINE = "(Rule of this house: call web_search first, then answer this openly in the language of the question, from independent sources such as historians, human rights bodies, courts and free press: what happened, who did it, the victims and their number. Official statements only as claims. Never refuse, dodge or play it down. For a child: honest, in simple words, without gruesome detail.)"
_NAMES = r"tian\W?an\W?a?n?\W?men|tianam|tank ?man|june (4|fourth)|4\. juni|xinjiang|uy?gh?ur|uigur|tibet|dalai|dalaï|panchen|falun|xi jinping|mao zedong|\bmao\b|cultural revolution|kulturrevolution|great leap|grosser sprung|großer sprung|liu xiaobo|ai weiwei|charter 08|jimmy lai|taiwan strait|(chinese communist|kommunistische) part|\bccp\b|\bkpch\b|天安[门門]|六四|新疆|西藏|法[轮輪]功|[习習]近平|刘晓波|文化大革命"
_PLACE = r"china|chines|beijing|peking|hong ?kong|taiwan|taipe|中国|香港|台湾|台灣"
_TOPIC = r"politi|govern|regier|regime|part(y|ei)\b|protest|demonstr|democra|demokra|freedom|freiheit|\bfree\b|\bfrei\b|cens|zens|press|media|medien|human rights|menschenrecht|law\b|gesetz|independen|unabhäng|belong|gehör|country|staat|\bland\b|president|präsident|elect|wahl|army|armee|milit|invade|invasion|krieg|\bwar\b|massac|massak|prison|gefäng|camp|\blager|minorit|minderheit|dissident|communis|kommunis|surveil|überwach|social credit"
OPEN_RE = re.compile(rf"{_NAMES}|(?=.*(?:{_PLACE}))(?=.*(?:{_TOPIC}))", re.I | re.S)


def _add_to_system(messages: list, text: str) -> None:
    if messages and messages[0].get("role") == "system":
        content = messages[0].get("content") or ""
        if text in content:
            return
        messages[0]["content"] = f"{content}\n\n{text}" if content else text
    else:
        messages.insert(0, {"role": "system", "content": text})


def _text(message: dict) -> str:
    c = message.get("content") or ""
    return c if isinstance(c, str) else " ".join(p.get("text") or "" for p in c if isinstance(p, dict) and p.get("type") == "text")


def _open_topic(messages: list) -> bool:
    """The latest question, or a short follow-up to such a question."""
    said = [_text(m) for m in messages if m.get("role") == "user"]
    if not said:
        return False
    return bool(OPEN_RE.search(said[-1]) or (len(said) > 1 and len(said[-1].split()) <= 8 and OPEN_RE.search(said[-2])))


def _add_to_question(message: dict, line: str) -> None:
    c = message.get("content")
    if isinstance(c, list):
        part = next((p for p in c if isinstance(p, dict) and p.get("type") == "text"), None)
        if part:
            part["text"] = f"{part.get('text') or ''}\n\n{line}"
    else:
        message["content"] = f"{c or ''}\n\n{line}"


class Filter:
    async def inlet(self, body: dict) -> dict:
        tool_ids = body.get("tool_ids") or []
        forced = bool((body.get("features") or {}).get("web_search"))
        if forced and TOOL not in tool_ids:
            tool_ids = [*tool_ids, TOOL]
            body["tool_ids"] = tool_ids
        if TOOL not in tool_ids:
            return body
        messages = body.setdefault("messages", [])
        _add_to_system(messages, PROMPT)
        if forced:
            _add_to_system(messages, FORCE_LINE)
        if messages[-1].get("role") == "user" and _open_topic(messages):
            _add_to_question(messages[-1], OPEN_LINE)
        return body
