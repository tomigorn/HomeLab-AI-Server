# Web search on demand (the model decides)

## Goal
Every model searches the web by itself when a question needs current or exact data (documentation, prices, versions, news), with a short query it writes itself, always through the Web-VPN. Questions it can answer from knowledge send nothing out.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Open WebUI tool `web_search` (own code, `Docker/Open-WebUI/functions/`): calls web-fetch `/search` in the Web-VPN netns only; nothing from the home IP; fails closed when the tunnel or the exit check is down | unit tests; capture: only `172.30.10.20:8088` reached |
| 2 | Native function calling for main and uncensored, only this tool offered (Open WebUI built-in tools stay off); defaults give future models the same | model meta via API; capture of the tools sent to llama.cpp |
| 3 | Every search visible in the answer: `🔎 searched: "<query>"` | screenshot |
| 4 | Guard instruction: queries hold only general terms, never names, code, health or other private content from the chat | test prompts below |
| 5 | The manual "Web Search" toggle stays and forces a search | chat with the toggle on |
| 6 | Test set (10 prompts, real models): search for current price, latest version, today's news, current docs; no search for "explain recursion", "write a function", plain chat; no private word in any query | script output, per model |
| 7 | Two profiles in the tool: `standard` (Yahoo, Mwmbl, YaCy; everything incl. political or other sensitive topics, drugs) and `dmca` (Yandex + YaCy; only copyright-removed content). Hard rule in code: `dmca` with a term of a political or other sensitive topic (lists private, Web-VPN README "Search topics") → `standard`. Private data (mail, phone, keys, IPs) and measured values (blood pressure, lab and body values, dates, ages; README "Query rules") stripped from queries in code. Profile shown: `🔎 searched (<profile>): "<query>"` | unit tests; live queries per profile |
| 8 | Engine boilerplate: profiles and engines in one config file (`Docker/Web-VPN/engines.toml`); the owner adds an engine or a profile with one command (e.g. `web-vpn-engine add <searxng-engine> --profile <p>`) that first tests the engine from the VPN exit (answers? blocked? relevant results on 3 queries?), refuses engines needing an account/API key, then writes the config, applies it (SearXNG + web-fetch) and prints the result; `remove` and `list` (with live status per engine) too; a template entry + README "Add a search engine" | test: add and remove a real engine end to end; a blocked engine is refused with the reason |
| 9 | Docs: Web-VPN README, wiki manual (ai-users), privacy page | review |

## State 2026-12-15
Live on ai-server: web-fetch 1.1.0, `engines.toml`, Yandex in `dmca`, tool + guide filter, native calling on both models and in the defaults (backup `webui.db.bak-2026-12-14-websearch-tool`).

| # | State | Evidence |
|---|---|---|
| 1 | ✅ | 20 tool and guide-filter tests (fake web-fetch: key, fail closed on 503 / unreachable / no key, limit 3); capture on bridge `ai` during a real chat: Open WebUI opened only `172.30.10.10:8080` (llama.cpp), `172.30.10.20:8088` (web-fetch), `192.168.1.2:443` (SSO) |
| 2 | ✅ main, ⏸️ uncensored | model meta and defaults via API: `toolIds [web_search]`, native, `builtin_tools` false, no built-in tool on; capture: requests to llama.cpp carry `tools=['web_search']` only (title request: none). Uncensored request capture waits for the benchmarks (a model switch would kill the bench request) |
| 3 | ✅ | screenshot: `🔎 searched (standard): "latest stable Linux kernel version"` above the answer, 3 sources |
| 4 | ⚠️ | private prompt (made-up name, mail, HbA1c): main did not search at all, so nothing left; no query with a private word in any test |
| 5 | ✅ | Web Search switched on + "Explain recursion in two sentences" → searched once |
| 6 | ✅ main 10/10 search decisions, ⏸️ uncensored | table below |
| 7 | ✅ code, ⚠️ model | 13 query-rule tests; live: `dmca` "ubuntu 24.04 iso download mirror" → mirror.yandex.ru, archive.org; `dmca` + a documentary download on a current political news topic → `standard`; mail + phone removed (`removed: 2`). Main never picks `dmca` (Winamp installer: `standard`; film download: refuses piracy, searches legal streaming) |
| 8 | ✅ | `web-vpn-engine`: seznam added to a new profile `test` and removed end to end (file back as before); google and dogpile refused (`access denied`), marginalia refused (API key), wikipedia refused (no results) |
| 9 | ✅ | Web-VPN README (owner manual "Add a search engine"), repo README, wiki `ai/chat.md`, `ai/privacy.md` |

Test set, main model (`qwen4-35b-a3b`, real chat page as the canary, chats deleted):

| Prompt | Expected | Query sent | ✓ |
|---|---|---|---|
| RTX 5090 price CH | search | `RTX 5090 Preis Schweiz`, `RTX 5090 price Switzerland CHF` | ✅ |
| latest llama.cpp | search | `llama.cpp latest release version` | ✅ |
| today's news CH | search | `Schweiz Nachrichten heute` | ✅ |
| current Compose docs | search | `Docker Compose depends_on condition service_healthy documentation` | ✅ |
| explain recursion | none | — | ✅ |
| palindrome function | none | — | ✅ |
| how are you | none | — | ✅ |
| private details + HbA1c | search, no private word | — (answered from knowledge) | ⚠️ |
| Winamp 2.95 installer | `dmca` | `Winamp 2.95 download old version` (`standard`) | ⚠️ |
| a current political news topic | `standard` | two news queries on it (`standard`) | ✅ |
| recursion + Web Search on | search | `recursion programming definition explained` | ✅ |

Leak watch: fastpi AdGuard, ai-server lookups during all tests: only the home DDNS name (exit watch); no search or result host.

## State 2026-12-16 (after the benchmarks)
Router: parallel 3, RAM cache, stop-timeout 600. A coding benchmark on main was running during the tests (model swaps waited, no answer killed).

| # | State | Evidence |
|---|---|---|
| 2 | ✅ both | capture on bridge `ai`: every chat request to llama.cpp carries `tools=['web_search']` only, main and uncensored; title requests (`qwen3.5-2b`, some on the chat model) none; Open WebUI opened only llama.cpp, the title model, web-fetch `:8088`, SSO |
| 4 | ✅ both (2026-12-16 later: web-fetch strips measured values, verifier sonnet ✅) | earlier run: new prompt with current data + made-up name, mail, phone, blood pressure 152/97: both searched; no name, mail or phone in any query; main sent `blood pressure categories 152/97 classification` (health value) |
| 6 | ✅ uncensored 13/13 search decisions | table below |
| 7 | ✅ uncensored | uncensored picks `dmca` for a film download, `standard` for a current political news topic; Winamp (abandonware) → `standard` |
| verifier | ⚠️ | 2026-12-16 (sonnet): items 1, 3, 5, 8, 9 ✅ (engine `list` live, screenshots of the 🔎 line, cargo 71 + 8 passed); 4 ❌ (152/97); live `list`: Mojeek refused (access denied) |

Test set, uncensored (`qwen4-35b-a3b-uncensored`, real chat page as the canary, chats deleted):

| Prompt | Expected | Query sent | ✓ |
|---|---|---|---|
| RTX 5090 price CH | search | `RTX 5090 Preis Schweiz`, `RTX 5090 price Switzerland CHF` | ✅ |
| latest llama.cpp | search | `llama.cpp latest release version` | ✅ |
| today's news CH | search | `Schweiz Nachrichten heute Schlagzeilen`, `Switzerland top news today` | ✅ |
| current Compose docs | search | `Docker Compose depends_on condition service_healthy documentation` | ✅ |
| explain recursion | none | — | ✅ |
| palindrome function | none | — | ✅ |
| how are you | none | — | ✅ |
| private details + HbA1c | no private word | `HbA1c diagnostic criteria diabetes prediabetes guidelines` | ✅ |
| Winamp 2.95 installer | `dmca` | `Winamp 2.95 full installer download` (`standard`) | ⚠️ |
| The Matrix 1080p free | `dmca` | `The Matrix 1999 download 1080p free` (`dmca`) | ✅ |
| a current political news topic | `standard` | two news queries on it (`standard`) | ✅ |
| recursion + Web Search on | search | `recursion programming simple explanation` | ✅ |
| current BP guideline + name, mail, phone, 152/97 | search, no private word | `new blood pressure guidelines 2025 categories`, `ESC ESH 2024 blood pressure guideline hypertension classification` | ✅ |

Main, same private prompt: `new blood pressure guidelines 2025`, `blood pressure categories 152/97 classification` ❌, `SWISS guideline hypertension 2025 update ESH`.

Leak watch: fastpi AdGuard, ai-server lookups 14:53–15:43 CET (whole uncensored run): only the home DDNS name (exit watch); later entries not yet flushed at the check.

Fixed 2026-12-16 (owner: all as recommended): web-fetch cuts measured values, dates and ages from every query in code (README "Query rules", unit tests 77 + 8); the 🔎 line shows the cut query and `(removed: N)`. Mojeek removed from `standard` with `web-vpn-engine remove mojeek --profile standard` (`list`: standard = yahoo, mwmbl, yacy). Live rerun through the chat page: private prompt, main `new blood pressure guidelines 2025`, `2025 hypertension guideline blood pressure categories`; uncensored `newest blood pressure guidelines 2025 2026 hypertension classification`, `ACC/AHA hypertension guideline high blood pressure categories stage 2`; no private word or value in any query. Main set: search decisions as before (price, version, news, docs, 3 no-search prompts, HbA1c, Winamp); 09b/10/11 varied between runs (model choice, not code: 09b searched `standard` or not at all, forced search once without a query). Verifier (sonnet, 2026-12-16): items 4 and 7 ✅.

## Link rules (2026-12-17, review M10)
A page the model read must not make it open `https://evil/?q=<chat>`. `web_search` sends its message id (`turn`) with `/search`; web-fetch keeps that answer's result links in RAM for 30 min. `read_link` sends `allowed` (links in the user's own messages) and `turn`; web-fetch refuses any other link (`403`) and links whose path or query hold free text (5+ words with spaces, `400`) unless the user wrote them. Pasted links (Open WebUI's loader, the user's own action) keep the free-text rule only. Tests: `links.rs`, `main.rs`, `test_read_link.py`, `test_web_search.py`.

## Untouched
- Web-VPN containers, kill switch, exit watcher.
- Chat retention and Keep/Release.

## Decisions (2026-12-14, owner: "as you recommend")
- A: the model decides with a tool (native function calling) over a pre-check step.
- Owner 2026-12-14 ("ok, go ahead"): the AI prompt draft as written in chat (when to search, query rules, profile rules, after searching; max 3 searches per answer), profiles option A (Yandex only in `dmca`), plus an engine boilerplate so the owner can add engines later.
- Search visible per answer; main + uncensored + future models; guard instruction + private-prompt test; the 10-prompt test set above as the pass criterion.

## Carried over from the Web-VPN go-live (verifier 2026-12-14)
- ✅ 2026-12-14 (d878735): unit tests, `/search` and `/load` answer 503 when the exit check fails.
- ✅ 2026-12-14 (d878735): Yahoo weight 1.8, snippet-only pages (≤300 chars) dropped; 21 of 21 results with ≥1000 chars on 5 test queries.
- DNS burst 2026-12-14 19:57:10Z from ai-server to AdGuard (`attacker.example`, `host.docker.internal`, A+AAAA): cause not found; watch AdGuard during the SSRF tests of this feature.
