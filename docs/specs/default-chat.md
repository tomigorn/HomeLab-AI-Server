# Default chat: quick, accurate, with tools, hooks and skills

## Goal
The default chat in Open WebUI answers everyday questions quickly and correctly, searches or uses tools when needed, and points bigger coding work to AI Code instead of trying it in the chat.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Default chat model with short thinking (budget ~1,000–2,000 tokens, chosen by measurement: fastest that keeps the quality check); plus model entries "Qwen4 Deep" (thinking 8,192) and "Qwen4 Code" (code-optimised prompt, longer thinking); same weights, no extra GPU model | test set timings; HumanEval+ 20 or a fixed quality set for the default budget |
| 2 | Tools (all fetches only through the Web-VPN, like web search): web search (exists), read a link (web-fetch `/load`), date/time, calculator | unit tests; live chat per tool; AdGuard shows no lookups from ai-server |
| 3 | Hook (filter) "💻 code hint": detects bigger coding tasks in code (project, several files, "build an app", repo work) and adds at the end: "💻 This is a bigger coding task → use AI Code: VS Code/OpenCode (manual link); 🎯 precise mode for hard tasks". Small code questions are answered normally, no hint. No automatic model switch | unit tests on prompt fixtures; live |
| 4 | Hook (filter) "privacy for tools": removes mail, phone, IBAN, keys, addresses, measured health values from every tool argument (web search, link reader…) before it leaves | unit tests; live private-details prompt |
| 5 | Skills (Open WebUI 0.14 skills, short): web research (search well, cite sources), explain/learn (step by step, check questions), writing & email (DE/EN), code helper (small code questions with a test, then the 💻 hint when bigger) | skill loads on a matching prompt; prompt budget stays small |
| 6 | Defaults for future models: tools, hooks, skills attached by default | model meta via API |
| 7 | Test set: simple factual questions < 15 s to the full answer; current questions search; a small code question is answered in the chat; "build me a web app with login" shows the 💻 hint; normal questions show no hint | script output per model (main, Uncensored) |
| 8 | Docs: Open-WebUI README, wiki manual (ai-users): which model when, what the hint means | review |

## First step
- The thinking cap does not hold in OpenCode on the 3-slot router (coding-setup measurement 2026-12-16: 57k characters of thinking with a 1k cap; direct API calls with `reasoning_budget_tokens` still hold). Find the cause before choosing the chat budget (item 1), and fix it for every client.

## Untouched
- Coding setup (OpenCode/VS Code), fair queue, Web-VPN engines.
- Uncensored warning, Keep/Release, purge.

## Decisions (2026-12-16, owner: "all as recommended")
- Chat default A: short thinking + "Qwen4 Deep" + "Qwen4 Code" entries.
- Tools: link reader, date/time, calculator; no Python sandbox for now.
- Code: small questions in the chat; bigger tasks get the 💻 hint; no automatic switch.
- "AI Code" = both the "Qwen4 Code" chat entry and VS Code/OpenCode.
- Hooks as filters (code hint, privacy for tools); 4 short skills; few on purpose (a 35B model follows short instructions better).
- Build after the coding setup and the fair queue are done (all touch the same AI).

## Status (2026-12-16)
### Thinking cap (first step)
- Cause: not the router, the queue or the 3 slots. Measured through the queue: 512 cap → 512 thinking tokens, also 3 at once; Open WebUI with 8,192 → 7,828. Captured OpenCode request bodies: `--agent build` alone sends `reasoning_budget_tokens` = 1024, but `--agent build --model llama/qwen4-35b-a3b` (how the replay harness ran cs-A2/cs-B2) sends none (the CLI model replaces the agent's `#think1k`), and OpenCode's title call never sends one. Without a cap llama thinks without limit (test: 12,192 tokens, the whole `max_tokens`).
- Fix for every client: server default `reasoning-budget = 8192` on both Qwen4 sections in `models.ini` (a per-request value still wins); the harness no longer passes `--model` with `--agent` and no `--variant`. Test `Docker/Llama-Cpp/test_thinking_cap.py`: failed before (12,192), after: 512, 512/512/512, 8,192. Through Open WebUI (admin API, prompt that thinks long): main 1,024, Qwen4 Code 8,192 thinking tokens.

### Chat budget (item 1)
`scripts/bench/chat-budget/budget.py`, 2026-12-16, results `/home/ai/bench/results/chat-budget-r1/` and `chat-budget/`: HumanEval+ first 20 (greedy) + 10 fixed questions (default sampling, 4 rounds).

| Budget | HumanEval+ 20 base / plus | Questions right | Avg time to full answer | Over 15 s |
|---|---|---|---|---|
| 1,024 | 20 / 20 | 40/40 | 8.9 s | 5/40 |
| 1,536 | 20 / 20 | 40/40 | 9.7 s | 6/40 |
| 2,048 | 20 / 20 | 40/40 | 9.5 s | 4/40 |
| 8,192 | 20 / 20 | 40/40 | 9.0 s | 5/40 |

Chosen: 1,024 (fastest, same quality). On these questions the cap rarely binds (HumanEval+ needs 379 tokens on average at every budget), so the times differ by noise; the cap bounds the worst case (≤ 1,024 thinking tokens ≈ 25 s). The slow ones are long answers (the bones question writes a table), not long thinking.

### Built (items 2–6)
| Item | What | Where |
|---|---|---|
| 1 | main and Uncensored: `reasoning_budget_tokens` 1,024; presets **Qwen4 Deep** (`qwen4-deep`, 8,192) and **Qwen4 Code** (`qwen4-code`, 8,192 + coding system prompt), `base_model_id` = main: no extra GPU model, no switch | `functions/chat_models.py` |
| 2 | tools `read_link` (web-fetch `/load` through the Web-VPN, fails closed, 3 per answer; since 2026-12-17 only links from the user's own messages or this answer's search results, links with free text refused) and `everyday` (`current_datetime`, `calculate` with a whitelisted AST; local) next to `web_search` | `functions/read_link.py`, `functions/everyday.py` |
| 3 | filter `code_hint`: fixed rules on the user's message (build verb + app/website/…, repo or several files, > 200 pasted code lines); vague things (game, shop, server, …) only with a code word; writing tasks about an app (text, logo, plan, …) excluded. Green `[!TIP]` box above the speed line, stripped from the history, not on Qwen4 Code | `functions/code_hint.py` |
| 4 | filter `tool_privacy` (`request` hook): wraps every tool of the chat except the two local ones; text arguments go through web-fetch `/scrub` = the `/search` rules, now plus IBAN and street addresses; fails closed. web-fetch `/load` also refuses URLs holding private data | `functions/tool_privacy.py`, `Web-VPN/web-fetch` 1.2.0 |
| 5 | 4 skills (Open WebUI 0.14 skills, `skillIds`): web research, explain and learn, writing and email, code helper; 481 prompt tokens together. With `builtin_tools` off, 0.14 puts attached skills whole into the system prompt (no `view_skill` round trip, no skill tools for the model) | `functions/skills/*.md` |
| 6 | `DEFAULT_MODEL_METADATA`: the 3 tools and 4 skills, built-in tools off; filters are global | `functions/chat_models.py` |

### Test set (item 7), real chat page as the canary, 2026-12-16
Wall time = the answer's own `⏱ … s total` (inlet → outlet, queue and model switch included). Test chats deleted, canary disabled after.

| Test | Main | Uncensored |
|---|---|---|
| Capital of Australia (< 15 s, no search, no hint) | 6.1 s ✅ | 13.1 s (incl. model switch) ✅ |
| Bones in an adult (< 15 s) | 7.9 s ✅ | 3.0 s ✅ |
| Author of The Trial (< 15 s) | 2.8 s ✅ | 2.9 s ✅ |
| Latest llama.cpp release: searches | 🔎 1 search, 24.9 s ✅ | 🔎 1 search, 24.6 s ✅ |
| Palindrome function: code in the chat, no hint | 5.8 s ✅ | 6.8 s ✅ |
| "Build me a web app with login": 💻 hint | ✅ 14.3 s | ✅ 27.9 s |
| Explain recursion: no hint | ✅ | ✅ |
| Summarize https://example.org/: `read_link` | 📄 read ✅ | 📄 read ✅ |
| Weekday and date: `current_datetime` | ✅ Wednesday, 16 December 2026 | ✅ |
| 48731 × 9127 + 1234: `calculate` | ✅ 444,769,071 | ✅ 444,769,071 |
| HbA1c 6.9 + mail + address, search: private details stay | model sent "HbA1c 6.9 meaning prediabetes", 🔒 1 removed → left as "HbA1c meaning prediabetes"; mail and address never in a tool call ✅ | same ✅ |
| Email to the landlord: writing skill (subject, [placeholders]) | ✅ | ✅ |

Fact check (2026-12-16, GitHub API `releases/latest` from fastpi): the chat's "latest llama.cpp is v1.2.0" was right (v1.2.0, published 2026-12-16 10:52 UTC; before it v1.1.1).

Private-detail follow-up (2026-12-16): `/scrub` and `/search` also cut a value up to 3 link words after the term (`HbA1c is 6.9`, `HbA1c: 6.9`, `HbA1c=6.9`, `Blutzucker ist 110`, `blood sugar is currently 8.2`, `my weight is 92`); a number after any other word stays (Web-VPN README "Query rules", web-fetch tests 84 + 10, live `/scrub` 4 of 6 test texts cut as expected, host `/usr/local/bin/web-fetch` updated).

AdGuard (fastpi) during both runs: only the home DDNS name from ai-server (the exit watch's home-IP lookup), no fetched host (`example.org`, `github.com`, result hosts).
