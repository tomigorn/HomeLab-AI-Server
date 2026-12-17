"""
title: Web search guide
description: Tells the model when and how to use the web_search tool (owner-approved text, 2026-12-14) whenever the tool is offered; the chat's Web Search switch makes it search at least once.
version: 1.0.0
"""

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


def _add_to_system(messages: list, text: str) -> None:
    if messages and messages[0].get("role") == "system":
        content = messages[0].get("content") or ""
        if text in content:
            return
        messages[0]["content"] = f"{content}\n\n{text}" if content else text
    else:
        messages.insert(0, {"role": "system", "content": text})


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
        return body
