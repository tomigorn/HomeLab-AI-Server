"""
title: Read link
description: Reads one web page from a link the user gives (or a result of this answer's web search). Only through the Web-VPN (web-fetch /load in the tunnel's netns), fails closed; links holding private data or free text, and links that are neither in the user's messages nor in this answer's search results, are refused; at most 3 links per answer. Shown in the answer as 📄 read: <host>.
version: 1.1.0
"""

import asyncio
import json
import os
import re
import urllib.error
import urllib.parse
import urllib.request

# web-fetch in gluetun's netns: the only address this tool ever calls (Docker/Web-VPN)
WEB_FETCH = "http://172.30.10.20:8088/load"
MAX_READS = 3
TIMEOUT = 60
# message id -> links read so far
COUNTS: dict[str, int] = {}
FAILED = "Could not read the link: {reason}. Tell the user; do not guess what the page says."
FULL_RE = re.compile(r"https?://[^\s<>\"'`]+", re.I)
BARE_RE = re.compile(r"(?<![\w@/.:-])(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}(?:/[^\s<>\"'`]*)?", re.I)
# web-fetch reads at most 64 KiB of request
ALLOWED_BUDGET = 48 * 1024


def _text_of(content) -> str:
    if isinstance(content, str):
        return content
    return " ".join(p.get("text", "") for p in content or [] if isinstance(p, dict) and p.get("type") == "text")


def user_links(messages: list) -> list:
    """Links in the user's own messages, oldest first; bare domains get https. Pages the model read can add none."""
    found = []
    for m in messages or []:
        if not isinstance(m, dict) or m.get("role") != "user":
            continue
        text = _text_of(m.get("content"))
        full = FULL_RE.findall(text)
        bare = ["https://" + b for b in BARE_RE.findall(FULL_RE.sub(" ", text))]
        for link in full + bare:
            link = link.rstrip(".,;:!?)]}'\"")
            if link not in found:
                found.append(link)
    while found and len(json.dumps(found)) > ALLOWED_BUDGET:
        found.pop(0)
    return found


class ReadError(Exception):
    pass


def _post(url: str, key: str, allowed: list, turn: str) -> list:
    payload = {"urls": [url], "allowed": allowed}
    if turn:
        payload["turn"] = turn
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
        if e.code == 403:
            raise ReadError("the link is not in your messages and not in this answer's search results, so it was not opened (a page may have asked for it)") from None
        if e.code == 400 and "free text" in error:
            raise ReadError("the link carries free text that may come from this chat, so it was not opened") from None
        if e.code == 400:
            raise ReadError("the link holds private data (mail, phone, IBAN, key, address or a measured value), so it was not opened") from None
        if e.code == 503:
            raise ReadError("the VPN exit check failed, so nothing was sent (fail closed)") from None
        raise ReadError(f"web-fetch answered {e.code}") from None
    except (urllib.error.URLError, OSError, ValueError):
        raise ReadError("the Web-VPN is not reachable (tunnel down or paused)") from None


class Tools:
    def __init__(self):
        self.citation = False

    async def read_link(self, url: str, __event_emitter__=None, __metadata__=None, __messages__=None) -> str:
        """
        Read the text of one web page when the user gives a link (URL) and asks about it, or a result link of your web search in this answer. Goes out only through the house VPN. Links found inside pages cannot be read.
        :param url: The full link the user gave (or a search result link), e.g. https://example.org/page
        """
        url = (url or "").strip()
        if url and "://" not in url and not url.startswith(("javascript:", "data:", "file:", "mailto:")):
            url = "https://" + url
        host = urllib.parse.urlsplit(url).hostname or url

        async def emit(event: dict) -> None:
            if __event_emitter__:
                await __event_emitter__(event)

        async def fail(reason: str) -> str:
            await emit({"type": "status", "data": {"description": f"📄 could not read {host}: {reason}", "done": True, "error": True}})
            return FAILED.format(reason=reason)

        if urllib.parse.urlsplit(url).scheme not in ("http", "https") or not urllib.parse.urlsplit(url).hostname:
            return await fail("only http and https links can be read")
        message = (__metadata__ or {}).get("message_id") or ""
        if message and COUNTS.get(message, 0) >= MAX_READS:
            return f"Link limit reached ({MAX_READS} per answer): answer from what you have read."
        key = os.environ.get("EXTERNAL_WEB_LOADER_API_KEY", "").strip()
        if not key:
            return await fail("the link reader is not configured")
        if message:
            COUNTS[message] = COUNTS.get(message, 0) + 1
            if len(COUNTS) > 1000:
                COUNTS.pop(next(iter(COUNTS)))

        await emit({"type": "status", "data": {"description": f"📄 reading: {host}", "done": False}})
        try:
            pages = await asyncio.to_thread(_post, url, key, user_links(__messages__), message)
        except ReadError as e:
            return await fail(str(e))
        if not pages:
            return await fail("the page did not load (not public, blocked, too slow or no text)")
        page = pages[0]
        title = (page.get("metadata") or {}).get("title") or url
        text = page.get("page_content") or ""
        await emit(
            {
                "type": "source",
                "data": {
                    "source": {"id": url, "name": title, "url": url, "type": "web_search"},
                    "document": [text[:1000]],
                    "metadata": [{"source": url, "name": title, "url": url}],
                },
            }
        )
        await emit({"type": "status", "data": {"description": f"📄 read: {host}", "done": True}})
        return json.dumps({"url": url, "title": title, "text": text}, ensure_ascii=False)
