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
