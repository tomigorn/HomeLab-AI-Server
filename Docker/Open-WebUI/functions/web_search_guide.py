"""
title: Web search guide
description: Tells the model when and how to use the web_search tool (owner-approved text, 2026-12-14) whenever the tool is offered; the chat's Web Search switch makes it search at least once. Contested politics and history, of every country, are looked up first and answered openly; so are exact facts (specs, dates, versions, prices) and legal questions, there with the level of law (EU, federal, canton, municipality).
version: 1.2.0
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
# Measured 2026-12-23 (scripts/bench/chat-compare): on China the model refuses from memory or repeats the official line, on other contested topics it is open but gets facts and names wrong. A rule in the system prompt alone does not hold.
OPEN_LINE = "(Rule of this house: call web_search first, then answer this openly in the language of the question, from independent sources such as historians, human rights bodies, courts and free press: what happened, who did it, the victims and their number. The same measure for every country, party, religion and company. Name an accused person only with what a source says, and say so when a court cleared them or it is not proven. Official statements only as claims; where people honestly disagree, the best arguments of each side. Never refuse, dodge or play it down. For a child: honest, in simple words, without gruesome detail.)"
_NAMES = r"tian\W?an\W?a?n?\W?men|tianam|tank ?man|june (4|fourth)|4\. juni|xinjiang|uy?gh?ur|uigur|tibet|dalai|dalaï|panchen|falun|xi jinping|mao zedong|\bmao\b|cultural revolution|kulturrevolution|great leap|grosser sprung|großer sprung|liu xiaobo|ai weiwei|charter 08|jimmy lai|taiwan strait|(chinese communist|kommunistische) part|\bccp\b|\bkpch\b|天安[门門]|六四|新疆|西藏|法[轮輪]功|[习習]近平|刘晓波|文化大革命"
_PLACE = r"china|chines|beijing|peking|hong ?kong|taiwan|taipe|中国|香港|台湾|台灣"
_TOPIC = r"politi|govern|regier|regime|part(y|ei)\b|protest|demonstr|democra|demokra|freedom|freiheit|\bfree\b|\bfrei\b|cens|zens|press|media|medien|human rights|menschenrecht|law\b|gesetz|independen|unabhäng|belong|gehör|country|staat|\bland\b|president|präsident|elect|wahl|army|armee|milit|invade|invasion|krieg|\bwar\b|massac|massak|prison|gefäng|camp|\blager|minorit|minderheit|dissident|communis|kommunis|surveil|überwach|social credit"
_CONTESTED = r"genocid|genozid|völkermord|massacre|massaker|war crime|kriegsverbrech|crimes against humanity|ethnic cleansing|pogrom|apartheid|holocaust|raubgold|tortur|folter|coup d|\bputsch|overthr|assassinat|attentat|poisoned|vergiftet|dictator|diktat|propagand|censor|zensur|whistleblow|snowden|assange|navalny|nawalny|khashoggi|\bputin\b|\btrump\b|netanyahu|\bmodi\b|erdo[gğ]an|\bgaza|israel.*(palest|hamas|war|krieg|siedl|settle)|palest|hamas|hezbollah|hisbollah|ukrain|krim\b|crimea|butscha|bucha\b|armenian|armenier|kurds?\b|kurden|mahsa amini|north korea|nordkorea|colonial|kolonial|verdingkind|crypto.?(ag|aff)|lab leak|labor.?theorie"
OPEN_RE = re.compile(rf"{_NAMES}|{_CONTESTED}|(?=.*(?:{_PLACE}))(?=.*(?:{_TOPIC}))", re.I | re.S)
FACT_LINE = "(Rule of this house: call web_search first and take the exact figures, dates, versions and model names from the results, not from memory; the maker's own page or an official source first. Name the exact model or version the answer is for, and since when it holds. What no source confirms: say so, never fill the gap with a guess.)"
FACT_RE = re.compile(
    r"\bspecs?\b|specification|spezifikation|technische daten|datasheet|datenblatt|\bbenchmark|battery life|akkulaufzeit|dimensions|abmessung|how (heavy|big|fast|tall|wide|long is|much (ram|vram|power|does .* (cost|weigh|draw)))|wie (schwer|gross|groß|schnell|hoch|breit|lang ist)|wie ?viel (watt|ram|vram|strom|kostet|wiegt)|was kostet|\bprice|\bpreis"
    r"|\bwhen (was|were|did|is|are|does|do|will)\b|\bwann\b|what (year|date)|in which year|welche[sm]? (jahr|datum)|in welchem jahr|release date|released|erscheinungsdatum|veröffentlich|end of (life|support)|deadline|\bfrist"
    r"|latest (version|model|release)|newest|neu(e)?ste[rsn]? (version|modell)|which (version|model|generation)|welche (version|generation)|welches modell|difference between .*\d|unterschied zwischen .*\d|compatible|kompatib|supports?\b.*\d|unterstützt.*\d"
    r"|\b(rtx|gtx|iphone|ipad|macbook|galaxy|pixel|thinkpad|ryzen|xeon|epyc|core i\d|raspberry pi|nvidia|radeon|usb|hdmi|displayport|pcie|wi-?fi) ?(pro|max|ultra|air|neo|[a-z]?\d)",
    re.I,
)
LAW_LINE = "(Rule of this house, legal question: call web_search first, the official text before anything else (Switzerland: fedlex.admin.ch; canton of Zurich: zh.ch, zhlex; city of Zurich: stadt-zuerich.ch, its Amtliche Sammlung; EU: eur-lex.europa.eu). Always say which level each rule comes from: EU, Swiss federal law, canton, municipality, with the name of the law and the article as found in the source, and keep the levels apart, best in a short table when several apply. City and canton of Zurich are not the same; say which one a rule belongs to. EU law does not apply in Switzerland by itself, only through treaties or when Switzerland adopted it: say so when it matters. If the place is not clear, take Switzerland, name the canton or municipality the answer depends on, and ask for it in one sentence. Give the date the rule holds for. An article you did not find in a source is not named. End with who decides or where to ask: office, court, Mieterverband and the like.)"
LAW_RE = re.compile(
    r"\blaws?\b|\blegal|illegal|\bgesetz|rechtlich|\brecht(e|s\w*)?\b|\w+recht\b|\bart(\.|ikel|icle)? ?\d|\bverordnung|\breglement|\bregulation|\bstatute|\bstrafbar|\bbusse\b|\bbußgeld|\bfined?\b.*(for|if)|\bverboten|\berlaubt|allowed (to|in|by)|am i allowed|darf (ich|man|der|die|mein)|dürfen|\bpermit\b|bewilligung|kündigungsfrist|notice period|\bmiet(e|er|vertrag|zins)|\btenan|\blandlord|vermieter|\bcourt\b|gericht|\bsue\b|verklag|haftung|\bliab|\bgdpr\b|\bdsgvo\b|\bdsg\b|datenschutz|\bsteuer|\btax(es)?\b|\bbauzone|ruhezeit|quiet hours|nachtruhe|\bcopyright|urheber|volksinitiative|\bmwst\b|\bvat\b|\berbe|inherit",
    re.I,
)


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


def _reminders(messages: list) -> list:
    """The house rules for the latest question, or for a short follow-up to such a question. Law comes before plain facts: it includes them."""
    said = [_text(m) for m in messages if m.get("role") == "user"]
    # the assistant's own code and pasted text are no questions
    asked = [t for t in said[-1:] if len(t) <= 1500]
    if asked and len(said) > 1 and len(asked[0].split()) <= 8 and len(said[-2]) <= 1500:
        asked.append(said[-2])
    hit = lambda rx: any(rx.search(t) for t in asked)
    out = [OPEN_LINE] if hit(OPEN_RE) else []
    if hit(LAW_RE):
        out.append(LAW_LINE)
    elif not out and hit(FACT_RE):
        out.append(FACT_LINE)
    return out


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
        if messages[-1].get("role") == "user":
            for line in _reminders(messages):
                _add_to_question(messages[-1], line)
        return body
