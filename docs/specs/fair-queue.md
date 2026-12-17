# Fair queue for the local AI

## Goal
Several people and programs share one GPU and one loaded model at a time. A small queue in front of the llama.cpp router decides who goes next: chats before background jobs, round robin across users, no model starved (2026-12-15: an uncensored request waited ~40 min behind benchmark model switches). Each person sees their own place in line in the usage pill.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Model switch: the loaded model keeps taking requests while it has some; another model's request that waited 5 min (`MAX_WAIT_S`) stops new admissions, the running answers finish, then the model whose oldest request waited longest is loaded. A model with nothing waiting is left as soon as its answers finish and another model waits. Running answers are never cut. | unit tests; load test: uncensored request answered while main is kept permanently busy |
| 2 | Per user: while others wait for the same model, one user holds at most 2 of the 3 slots (`USER_CAP`); free slots go round robin (least recently served user first) | unit tests; load test: 2 users × 5 requests alternate |
| 3 | Priority: interactive before background. Background is admitted only while no interactive request waits, never into the last free slot of a model (`BACKGROUND_RESERVE=1`), and an interactive request for another model stops background admissions at once | unit tests; load test: a chat during a 3-stream background job starts within seconds |
| 4 | Classes: Open WebUI (peer `172.30.10.11`) and the coding API through the TLS proxy (`.30`) = interactive; the planner/eval models (`qwen3.8-flash-next`, `laguna-s-2.1`, so 🎯 precise mode) and every other peer (bench proxies on network `ai`, scripts on the host) = background; header `X-Queue-Class: background` lowers any request, `interactive` is honoured only from the host (`TRUSTED_PEERS`, its bridge gateways) | unit tests |
| 5 | User identity: Open WebUI's forwarded `X-OpenWebUI-User-Email` (trusted only from `.11`); coding API clients (TLS proxy `.30`) = bearer key + client certificate CN (`X-Queue-Client`, set by nginx), never a header they send; host scripts may name themselves with `X-Queue-User`; every other peer = its address; kept only as a keyed hash in RAM, never logged; `X-OpenWebUI-*` and `X-Queue-*` headers are not passed to llama | unit tests; log check |
| 6 | Proxy: every client goes through it (llama moves to the internal network `llama`, the queue takes llama's old address `172.30.10.10:8080` and the host port `127.0.0.1:<port>`); POSTs with a `model` are queued, everything else passes straight through; answers stream through unchanged (SSE); a client that disconnects leaves the queue or cancels its running answer; bearer key and size (`MAX_BODY_MB` 16, from `Content-Length` first) checked before any body byte is read: `401`/`413` | integration test with a fake llama; real chat |
| 7 | Fail closed: queue down = clients get a connection error / 502 (no route to llama exists without it) | stop test |
| 8 | Pill: own place and rough wait (`⏳ you're #2, ~1 min`), panel row "Your requests"; status JSON gets `mine {position, running, wait_s}` only for the viewer (from the login header `X-authentik-email`), no names, no other person's data; queue `/queue/*` answers only ai-status | unit + privacy tests; canary screenshot |
| 9 | Docs: README of `Docker/Llama-Queue`, Llama-Cpp/Open-WebUI/TLS-Proxy notes, wiki "why you wait, what the pill shows" | review |

## Untouched
- llama.cpp flags (3 slots, RAM cache, `stop-timeout 600`, `--models-max 1`): the queue never sends more than a model's slots at once, so llama's own batching stays.
- Title model `llama-task` (CPU, own connection), web search.

## Design
- `Docker/Llama-Queue` (Rust, hyper): `src/sched.rs` pure scheduler (time passed in, fully unit-tested), `src/class.rs` classing/identity, `src/main.rs` proxy. Slots and aliases are read from `Llama-Cpp/models.ini` (`parallel`, `alias`), so `qwen4-35b-a3b-nothink` counts as `qwen4-35b-a3b`.
- Position and wait: the scheduler is simulated forward on a copy (running answers end after the model's average duration, a switch costs 20 s), so the shown place follows all rules above.
- Rollback: `Docker/Llama-Queue/rollback.sh` (llama back on `ai` at `.10` with its host port, queue stopped).

## Decisions (2026-12-16, owner: "all as recommended")
- Switch to the longest-waiting model, max wait 5 min forces it, no starvation.
- ≤ 2 of 3 slots per user while others wait, round robin.
- Chats before background jobs (replaces "benchmarks first"); classes as in item 4.
- Pill shows only the viewer's own position and rough wait; status data stays free of user/chat/prompt fields.
- Pass criteria: uncensored answered within the max wait while main is permanently busy; 2 users × 5 requests alternate; background never blocks a chat; existing pill/privacy tests stay green.
- "Within the max wait" = admission at ≤ 5 min plus the time the already running answers need to finish (they are never cut); with short answers that is a few seconds.

## As built (2026-12-16)
- `Docker/Llama-Queue` 1.0.0 live 17:1x UTC; llama-server only on the internal network `llama` (`172.30.11.10`, no host port); ai-status 1.1.0 (`waiting` from the queue, `mine`); Open WebUI `ENABLE_FORWARD_USER_INFO_HEADERS=true` (backup `webui.db.bak-2026-12-16-fairqueue` in the data volume, checked: integrity ok).
- Tests: 19 scheduler + 9 classing + 7 proxy tests against a fake llama (streaming, slots, model never doubled, headers stripped, wrong key, pass-through, hang-up while running and while waiting, `/queue/*` only for ai-status), ai-status 20 tests incl. the strict privacy test with `mine`; all gate the image builds.

- 2026-12-17: `llama-queue:1.1.0` live; it also carries the image gate for ComfyUI (`<port>`, `gate.rs`, `imageblock.rs`), part of the image generation work that is in progress and paused (`image-generation.md`); the fair-queue rules above are unchanged.

- 2026-12-17 review fixes (`llama-queue:1.2.0`): M4 key and 16 MiB cap before the body (nginx `<port>` caps at 16 MiB too); queue jumping (M3) closed by the identity rules in items 4 and 5.

## Status
| # | Status | Evidence |
|---|---|---|
| 1 | ✅ | `test-load.sh starve`: 4 users keep main busy, uncensored first byte after 306 s (max wait 300 s + running answers + switch), done after 312 s; main served 81 requests meanwhile |
| 2 | ✅ | `test-load.sh alternate`: 3 blockers, then alice × 5 and bob × 5: admission rounds `a b a · b a b · a b a · b` (starts 0.0/2.1/4.2/6.4 s) |
| 3 | ✅ | `test-load.sh background`: 6 background streams, at most 2 running, a chat's first byte after 0.0 s |
| 4, 5 | ✅ unit tests | `tests/class.rs` |
| 6 | ✅ | proxy tests; live: Open WebUI, coding API (`ai-api.holy-grail.ch`, streamed), host scripts, wrong key 401 |
| 7 | ✅ | llama has no port and no other network; queue stopped (2026-12-16 live): coding API answers 504 after 5.0 s (TLS proxy `proxy_connect_timeout 5s`, `f36c412`), back to 200 after start |

Verifier 2026-12-16 (separate agent): all items pass — tests, topology, load tests (alternate a b a b…, background: chat first byte 0.0 s, starve: uncensored first byte 310 s with 87 main requests meanwhile), privacy (`mine` only with the login header, no mail in output, `/queue/status` 403 from the host), pill screenshots, test account disabled, rollback read.
