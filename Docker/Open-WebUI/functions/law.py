"""
title: Law
description: Reads Swiss law live from the official collections (federal law, all cantons, the city of Zurich and some municipalities), only through the Web-VPN. The official text is put into the answer by the program, word for word.
version: 1.0.0
"""

import asyncio
import json
import os
import re
import urllib.error
import urllib.request

# web-fetch in gluetun's netns: the only address this tool ever calls (Docker/Web-VPN)
WEB_FETCH = "http://172.30.10.20:8088/law"
TIMEOUT = 90
MAX_CALLS = 5
# message id -> calls so far; message id -> [(law, article)] read, for the official text under the answer (answer_stats.py)
COUNTS: dict[str, int] = {}
READ: dict[str, list] = {}
LEVELS = {"federal": "Bund", "canton": "Kanton", "municipality": "Gemeinde"}
NOTHING = "Nothing found in the official collection of {place}. {hint}NOT FOUND DOES NOT MEAN THERE IS NO RULE: never say that no rule exists, only that you did not find one. Name no article from memory. You may try another law or other words, or offer a web search."


def _post(body: dict, key: str) -> dict:
    req = urllib.request.Request(WEB_FETCH, data=json.dumps(body).encode(), headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"}, method="POST")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(req, timeout=TIMEOUT) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return {"place": "unknown"}
        raise


def name_of(law: dict) -> str:
    """OR, StGB; without an abbreviation the title."""
    parts = [p.strip() for p in (law.get("short") or "").split(",") if p.strip()]
    return min(parts, key=len) if parts else law.get("title") or law.get("number") or ""


class Tools:
    async def law(self, place: str, law: str = "", articles: str = "", words: str = "", __event_emitter__=None, __metadata__=None) -> str:
        """
        Read the official text of Swiss law, live. Use it for EVERY legal question about Switzerland, a canton or a municipality, before answering: never quote or number an article from memory. Call it once per level that matters (federal, canton, city). Not for EU or foreign law (web_search).
        :param place: "CH" for federal law, a canton ("ZH", "Bern", "Genève"), or a city ("Stadt Zürich"). The city and the canton of Zurich are two different places.
        :param law: Name or abbreviation of the law when you know which one rules it, in the language of the place. Federal: OR (contracts, rent, work), ZGB (family, inheritance, neighbours), StGB (crimes), SVG (traffic), ArG (working hours), DSG (data protection), KVG, AHVG, AIG, USG, TSchG. Every canton has an introduction act to the ZGB for neighbours, trees and distances ("EG ZGB"). City of Zurich: "Allgemeine Polizeiverordnung" (noise, night rest, public space). Empty when you do not know it.
        :param articles: Article numbers you expect, comma-separated ("266c, 266d"). Empty lets the words choose.
        :param words: 2-4 search words in the language of the law's place, nouns as a law would write them, the thing itself in the plural first ("Hunde Leinenpflicht", "chiens laisse", "cani guinzaglio", "Kündigung Krankheit Sperrfrist"). No names or private details.
        """
        message = (__metadata__ or {}).get("message_id") or ""

        async def status(text: str, done: bool, error: bool = False):
            if __event_emitter__:
                await __event_emitter__({"type": "status", "data": {"description": text, "done": done, **({"error": True} if error else {})}})

        if message and COUNTS.get(message, 0) >= MAX_CALLS:
            return f"Limit reached ({MAX_CALLS} per answer): answer from what you have read."
        key = os.environ.get("EXTERNAL_WEB_SEARCH_API_KEY", "").strip()
        if not key:
            return "The law search is not set up. Say so; name no article from memory."
        if message:
            COUNTS[message] = COUNTS.get(message, 0) + 1
            while len(COUNTS) > 500:
                COUNTS.pop(next(iter(COUNTS)))
        what = " ".join(x for x in (law, words) if x)[:60]
        await status(f"⚖️ reading the law: {place}, {what}", False)
        wanted = [a.strip() for a in re.split(r"[,;]| und | and ", articles or "") if a.strip()][:4]
        try:
            got = await asyncio.to_thread(_post, {"place": place, "law": law or "", "articles": wanted, "words": words or ""}, key)
        except Exception:
            await status("⚖️ the law search does not answer", True, True)
            return "The official source does not answer. Say so; name no article from memory; offer a web search."
        if got.get("place") == "unknown":
            await status(f"⚖️ no official collection for {place}", True)
            return f"There is no official collection for {place} here. Call law for its canton as well. Say that the municipality's own rules are missing here, use web_search for them and mark that part as not from the official text."
        laws = [l for l in got.get("laws") or [] if l.get("articles")]
        others = got.get("others") or []
        if not laws:
            await status(f"⚖️ nothing found: {place}, {what}", True)
            hint = "The city's search finds only titles of laws: name the law. " if "stadt" in place.lower() or "city" in place.lower() else ""
            if got.get("laws"):
                hint += f"The law {got['laws'][0].get('title')} was read, but the asked article or words are not in it. "
            if others:
                hint += "Other laws there: " + "; ".join(others) + ". "
            return NOTHING.format(place=place, hint=hint)
        out = []
        for l in laws:
            where = "Federal law" if l["level"] == "federal" else f"{'Canton' if l['level'] == 'canton' else 'Municipality'}: {l['place']}"
            out.append(f"## {where}: {l['title']} ({name_of(l)}, {l['number']}), version of {l['since']}")
            for a in l["articles"]:
                out.append(f"### {a['label']} {name_of(l)}" + (f": {a['heading']}" if a.get("heading") else "") + f"\n{a['text']}")
                if message:
                    READ.setdefault(message, []).append(({k: l.get(k) for k in ("level", "place", "title", "short", "number", "since", "url")}, a))
        while len(READ) > 300:
            READ.pop(next(iter(READ)))
        await status("⚖️ read: " + ", ".join(f"{a['label']} {name_of(l)}" for l in laws for a in l["articles"])[:160], True)
        tail = "\n\nOther laws found: " + "; ".join(others) if others else ""
        return (
            "\n\n".join(out) + tail + "\n\n(Answer the question from this text, first the answer, then why, in the language of the question. Name the article with its law (\"Art. 266c OR\") and the level it comes from. "
            "The program prints the full official text of every article you name below your answer: do not copy it, explain it. Name no article that is not above. What the text leaves open, say so. A rule you did not see here may still exist: never say that there is none, no minimum or no limit, unless the text says so.)"
        )
