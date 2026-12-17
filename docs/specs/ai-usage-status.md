# Live usage status in the chat

## Goal
Every `ai-users` member sees in Open WebUI, at a glance, whether the AI is free or busy (and why), how long a new request will roughly wait, which model is loaded and how much GPU/CPU/RAM is free. No names and no content of anyone's requests.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Status pill always visible at the top of the chat (also inside existing chats): `🟢 free` · `🟡 busy: N running, M waiting` · `🔴 benchmark running` · `🔄 switching model`; click → detail panel | verifier screenshots (new chat, existing chat, panel open) |
| 2 | Panel: state, queue (running/waiting), rough wait estimate, loaded model (main/Uncensored) and a pending switch, kind of work only (chat / coding API / benchmark), bars for GPU load, VRAM, CPU, RAM | screenshot; values vs `nvidia-smi`, llama.cpp `/slots` + `/metrics`, node values (±5 %) |
| 3 | Privacy: the status data holds no username, chat id, prompt or answer text; same data for every user | read the JSON; test asserts no user/chat fields |
| 4 | Status source: own small service (Rust) on ai-server reading llama.cpp `/slots` `/metrics`, the router's model state, GPU and host values and the benchmark flag; reachable only through the `ai` route behind the same login (same origin, e.g. `/ai-status`); never the llama API key in the browser | route test: without login → login redirect; curl from outside the route → refused |
| 5 | Refresh every 5 s while the page is visible; stops in a hidden tab; fails soft (pill grey "status unavailable", chat unaffected) | screenshot with the service stopped |
| 6 | Test cases: idle → 🟢; one test request → 🟡 "1 running"; second request → "1 waiting"; benchmark → 🔴 "benchmark running"; numbers match ±5 %; no user or chat text in the data | test script output |
| 7 | Docs: Open-WebUI README, wiki manual (ai-users) section "Is the AI busy?", CUSTOMIZATIONS-style post-update check | review |

## Untouched
- llama.cpp settings and the benchmark runs (the status only reads).
- Chat stats footer, Keep/Release, warnings.

## Decisions (2026-12-15, owner: "all as recommended")
- A: pill always visible + panel; all fields above; all `ai-users`; 5 s refresh; the test cases in item 6.
- Live request tests (🟡 cases) run after the benchmarks: a request on another model would kill a benchmark request (router `stop-timeout`); the 🔴 case is tested now on the running benchmark.

## As built (2026-12-15)
- Service `Docker/AI-Status` (Rust, only on network `ai`, no published port): only GETs llama router `/models`, `/slots` and `/metrics` with `?model=<loaded>&autoload=false` (checked in llama.cpp `server-models.cpp`: never loads a model), dcgm-exporter, `/proc`. Browser: `Docker/Open-WebUI/loader.js` (Open WebUI's `/static/loader.js` hook). Route `/ai-status`: Traefik `ai-status` / `ai-direct-status` (login, no-store, no `ai-wake`) → TLS proxy (Open WebUI port) → service. Details: README "Is the AI busy?".
- Update 2026-12-15: RAM is a stacked bar `programs · model data · free` (model data = page cache, i.e. the model files kept in RAM; `ram.programs_gib/cache_gib/free_gib/total_gib`). Mobile (≤ 640 px): compact pill below the header, panel as full-width bottom sheet with × and tap-outside, focus ring only for `:focus-visible`. Playwright check as canary: desktop 1440×900, Pixel 7, iPhone 14, pill bounding box vs header items.
- Update 2026-12-15 (2): mobile pill sits inside the header row (between title and right icons, `loader.js` `place()` + MutationObserver), so it cannot cover the banner or chat text; layout check now asserts no intersection with any visible text line or control in the top 200 px (banner present on new chat). CPU = busy logical CPUs ÷ physical cores (capped 100; `cpu_cores` field, 20 cores / 40 threads: raw 49 % = 98 %), hint "AI uses one thread per physical core"; GPU hint "low because the GPU waits for model parts in RAM" when GPU memory > 90 % and load < 50 %. Unit tests with `/proc/stat` and `/proc/cpuinfo` fixtures; the hints are checked with a mocked `/ai-status`.
- Benchmark flag: `/etc/ai-status/benchmark` (set by hand 2026-12-15 for chains D/E/F). 🔴 only while set **and** llama busy or switching, so a forgotten flag never shows 🔴 on an idle machine. Not tied to `/etc/ai-keep-awake` (that one also means "stay on" for other reasons) nor to container names (reading them would need the Docker socket).
- Kind of work: llama.cpp does not tell who sent a request, so: `benchmark` (flag), `coding API` (model not in Open WebUI), else `chat or coding API`.

## Status
| # | Status | Evidence |
|---|---|---|
| 1 | ✅ verifier 2026-12-15 (🟢/🟡/🔄 texts not seen live yet) | canary (ai-users): pill on new chat and existing chat, panel opens on click |
| 2 | ✅ verifier (switch row and chat/coding kinds not seen live) | panel fields as listed; live VRAM 10.9 GB vs nvidia-smi 11,167 MiB, GPU 27 vs 28 %, CPU 49.3 vs vmstat 49, RAM 7.7 GB vs `free` 7,874 MiB, running 1 = llama `requests_processing` 1 |
| 3 | ✅ unit test | `status_holds_no_user_chat_or_text`: prompt, answer, user, chat and conversation ids planted in the slot fixture never reach the JSON; only allow-listed fields |
| 4 | ✅ | no login: 302 to the login (both routes); TLS port without client cert 400; the service not reachable from the LAN; TLS proxy test: only CN `traefik`, GET only |
| 5 | ✅ verifier | 3 requests per 16 s visible, 0 while hidden; service stopped: grey "status unavailable", chat input still there |
| 6 | ✅ 2026-12-16 | `test-live.sh bench` 🔴 (2026-12-15) and `test-live.sh full` PASS: idle 🟢, 1 request 🟡 1 running, slots+1 requests → 3 running + waiting (3 slots), numbers vs nvidia-smi / free(1) / llama `requests_processing`, privacy strict (no marker, allow-listed keys only) |
| 7 | 🔨 README, wiki chat + privacy, `post-update-check.sh` written; wiki not rebuilt yet | |

## Test update 2026-12-16
- Test was outdated after chain G: RAM is programs/cache/free (checked against `free(1)`, parts must add up to total), GPU load vs the min..max of 4 nvidia-smi samples around a fresh status (±15 points), `running` vs llama `requests_processing` before/after, waiting needs slots+1 requests (slot count from `/slots`, 3 now), privacy check by key allow-list plus marker (no word match on values, self-test in the script).
- Found by the test: dcgm-exporter collected every 30 s (default), so the pill showed a stale GPU load and VRAM. `Docker/GPU-Exporter` now runs it with `-c 1000`.

## Live test after benchmarks
When chains D/E/F are done (no `aider-bench-*` or chain containers):
```sh
# ai-server (ssh ai-server-direct): clear the flag, then idle → 🟢, 1 request → 🟡 1 running, 2nd → 1 waiting, numbers ±5 %, no prompt text in the JSON
sudo rm /etc/ai-status/benchmark
bash ~/HomeLab-AI-Server/Docker/AI-Status/test-live.sh full
```

