"""
title: Web search
description: The model searches the web by itself when a question needs current or exact facts. Only through the Web-VPN (web-fetch /search in the tunnel's netns), fails closed, at most 3 searches per answer; every search is shown in the answer as 🔎 searched (<profile>): "<query>".
version: 1.1.0
"""

import asyncio
import json
import os
import urllib.error
import urllib.request

# web-fetch in gluetun's netns: the only address this tool ever calls (Docker/Web-VPN)
WEB_FETCH = "http://172.30.10.20:8088/search"
RESULTS = 3
MAX_SEARCHES = 3
TIMEOUT = 90
# message id -> searches so far
COUNTS: dict[str, int] = {}
FAILED = "Web search failed: {reason}. Tell the user the search did not work; do not guess current facts."


def label(profile: str, query: str) -> str:
    return f'🔎 searched ({profile}): "{query}"'


class SearchError(Exception):
    pass


def _post(payload: dict, key: str) -> dict:
    req = urllib.request.Request(
        WEB_FETCH,
        data=json.dumps(payload).encode(),
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
        method="POST",
    )
    # no proxy from the environment: the request must go straight to web-fetch
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(req, timeout=TIMEOUT) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        try:
            error = json.loads(e.read()).get("error", "")
        except Exception:
            error = ""
        if e.code == 400 and "private" in error:
            raise SearchError("the query held only private data; search again with general terms") from None
        if e.code == 503:
            raise SearchError("the VPN exit check failed, so nothing was sent (fail closed)") from None
        raise SearchError(f"web-fetch answered {e.code}") from None
    except (urllib.error.URLError, OSError, ValueError):
        raise SearchError("the Web-VPN is not reachable (tunnel down or paused)") from None


class Tools:
    def __init__(self):
        self.citation = False

    async def web_search(self, query: str, profile: str = "standard", __event_emitter__=None, __metadata__=None) -> str:
        """
        Search the web for current or exact facts (prices, versions, news, documentation). Goes out only through the house VPN.
        :param query: 3-8 general search words, like a person types into a search engine. Never private content: no names, e-mail addresses, phone numbers, health details, keys or code from the chat.
        :param profile: "standard" for everything (default). "dmca" only for content Western engines remove for copyright (films, series, music, books, software downloads); never for political or other sensitive topics.
        """
        query = " ".join((query or "").split())
        profile = (profile or "standard").strip().lower()

        async def emit(event: dict) -> None:
            if __event_emitter__:
                await __event_emitter__(event)

        async def fail(reason: str) -> str:
            await emit({"type": "status", "data": {"description": f'🔎 search failed ({profile}): "{query}": {reason}', "done": True, "error": True}})
            return FAILED.format(reason=reason)

        # per answer; API calls without a message id are not counted (nothing ties them together)
        message = (__metadata__ or {}).get("message_id") or ""
        if message and COUNTS.get(message, 0) >= MAX_SEARCHES:
            return f"Search limit reached ({MAX_SEARCHES} per answer): answer from the results you have, and say what is still open."
        if not query:
            return await fail("empty query")
        key = os.environ.get("EXTERNAL_WEB_SEARCH_API_KEY", "").strip()
        if not key:
            return await fail("web search is not configured")
        if message:
            COUNTS[message] = COUNTS.get(message, 0) + 1
            if len(COUNTS) > 1000:
                COUNTS.pop(next(iter(COUNTS)))

        await emit({"type": "status", "data": {"description": f'🔎 searching ({profile}): "{query}"', "done": False}})
        try:
            payload = {"query": query, "profile": profile, "count": RESULTS}
            if message:
                # read_link may open these result links in the same answer
                payload["turn"] = message
            answer = await asyncio.to_thread(_post, payload, key)
        except SearchError as e:
            return await fail(str(e))

        shown = label(answer.get("profile", profile), answer.get("query", query))
        results = [
            {"title": r.get("title", ""), "url": r.get("link", ""), "content": r.get("snippet", "")}
            for r in answer.get("results", [])
            if r.get("link")
        ]
        for r in results:
            await emit(
                {
                    "type": "source",
                    "data": {
                        "source": {"id": r["url"], "name": r["title"] or r["url"], "url": r["url"], "type": "web_search"},
                        "document": [r["content"][:1000]],
                        "metadata": [{"source": r["url"], "name": r["title"] or r["url"], "url": r["url"], "searched": shown}],
                    },
                }
            )
        await emit({"type": "status", "data": {"description": shown, "done": True}})
        if not results:
            return json.dumps({"searched": shown, "results": [], "note": "No results. Say so plainly; you may search once more with other terms."}, ensure_ascii=False)
        return json.dumps({"searched": shown, "results": results}, ensure_ascii=False)
