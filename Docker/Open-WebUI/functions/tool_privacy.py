"""
title: Privacy for tools
description: Before a tool call leaves the box, every text in its arguments goes through web-fetch's query rules (/scrub: mail, phone, IBAN, keys, IP and street addresses, measured health values, dates of birth, ages). Covers every tool, also future ones, except the local date and calculator; of the picture tools only the web look-up. Fails closed: without the rules the call is not made.
version: 1.0.0
"""

import asyncio
import json
import os
import urllib.request

try:
    from pydantic import BaseModel
except ImportError:  # unit tests outside Open WebUI
    BaseModel = object

# web-fetch in gluetun's netns, same rules as /search and /load (Docker/Web-VPN query.rs); /scrub itself sends nothing out
WEB_FETCH = "http://172.30.10.20:8088/scrub"
TIMEOUT = 10
# tools that never send anything out
LOCAL_TOOLS = {"calculate", "current_datetime"}
# tools of which only these arguments go out; the rest (a height in a picture wish) stays here and stays whole
OUTGOING = {"make_picture": {"look_up"}, "change_picture": {"look_up"}}
REFUSED = "The privacy check is not available, so the tool call was not made. Tell the user; do not guess."


def _scrub(texts: list, key: str) -> tuple[list, int]:
    req = urllib.request.Request(
        WEB_FETCH,
        data=json.dumps({"texts": texts}).encode(),
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
        method="POST",
    )
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(req, timeout=TIMEOUT) as resp:
        answer = json.loads(resp.read())
    out = answer["texts"]
    if len(out) != len(texts):
        raise ValueError("answer does not match")
    return out, int(answer.get("removed", 0))


def _strings(value, found: list):
    if isinstance(value, str):
        found.append(value)
    elif isinstance(value, list):
        for v in value:
            _strings(v, found)
    elif isinstance(value, dict):
        for v in value.values():
            _strings(v, found)


def _replace(value, clean: list):
    if isinstance(value, str):
        return clean.pop(0)
    if isinstance(value, list):
        return [_replace(v, clean) for v in value]
    if isinstance(value, dict):
        return {k: _replace(v, clean) for k, v in value.items()}
    return value


async def _updated(fn):
    try:
        from open_webui.utils.tools import get_updated_tool_function

        return await get_updated_tool_function(function=fn, extra_params={})
    except ImportError:
        return fn


def _guard(name: str, fn, emit):
    async def guarded(**kwargs):
        texts, here = [], {k: v for k, v in kwargs.items() if name in OUTGOING and k not in OUTGOING[name]}
        kwargs = {k: v for k, v in kwargs.items() if k not in here}
        _strings(kwargs, texts)
        removed = 0
        if texts:
            key = os.environ.get("EXTERNAL_WEB_SEARCH_API_KEY", "").strip()
            try:
                if not key:
                    raise ValueError("no key")
                clean, removed = await asyncio.to_thread(_scrub, texts, key)
            except Exception:
                return REFUSED
            kwargs = _replace(kwargs, list(clean))
        if removed and emit:
            noun = "detail" if removed == 1 else "details"
            await emit({"type": "status", "data": {"description": f"🔒 {removed} private {noun} removed before {name} left", "done": True}})
        return await (await _updated(fn))(**kwargs, **here)

    guarded.__privacy_guarded__ = True
    return guarded


class Filter:
    class Valves(BaseModel):
        priority: int = -10

    def __init__(self):
        self.valves = self.Valves()

    # "request" runs right before every model call, after the chat's tools are resolved: each outgoing tool is wrapped here
    async def request(self, body: dict, __metadata__: dict | None = None, __event_emitter__=None, **kwargs) -> dict:
        for name, tool in ((__metadata__ or {}).get("tools") or {}).items():
            fn = tool.get("callable") if isinstance(tool, dict) else None
            if name in LOCAL_TOOLS or fn is None or getattr(fn, "__privacy_guarded__", False):
                continue
            tool["callable"] = _guard(name, fn, __event_emitter__)
        return body
