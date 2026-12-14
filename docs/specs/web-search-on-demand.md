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
| 7 | Docs: Web-VPN README, wiki manual (ai-users), privacy page | review |

## Untouched
- Web-VPN containers, kill switch, exit watcher.
- Chat retention and Keep/Release.

## Decisions (2026-12-14, owner: "as you recommend")
- A: the model decides with a tool (native function calling) over a pre-check step.
- Search visible per answer; main + uncensored + future models; guard instruction + private-prompt test; the 10-prompt test set above as the pass criterion.

## Carried over from the Web-VPN go-live (verifier 2026-12-14)
- ✅ 2026-12-14 (d878735): unit tests, `/search` and `/load` answer 503 when the exit check fails.
- ✅ 2026-12-14 (d878735): Yahoo weight 1.8, snippet-only pages (≤300 chars) dropped; 21 of 21 results with ≥1000 chars on 5 test queries.
- DNS burst 2026-12-14 19:57:10Z from ai-server to AdGuard (`attacker.example`, `host.docker.internal`, A+AAAA): cause not found; watch AdGuard during the SSRF tests of this feature.
