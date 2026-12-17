# Llama-Queue

Fair queue in front of the llama.cpp router (spec `docs/specs/fair-queue.md`). Rust, `172.30.10.10:8080` on network `ai` (llama's old address) and `127.0.0.1:<port>` on the host; llama itself is only on the internal network `llama` (`172.30.11.10`), so nothing reaches it past the queue.

Version 1.3.0 (2026-12-17) also holds the image gate for ComfyUI on `<port>` (`src/gate.rs`, `src/imageblock.rs`; [Docker/ComfyUI](../ComfyUI/README.md), spec `docs/specs/image-generation.md`): an image job is the model `image` (a switch like any other: running answers finish), llama is unloaded before it, and after ComfyUI's `/free` the card goes back only once ComfyUI holds < 1 GiB (`/system_stats`, at most 60 s; 1.3.0, the fixed 1.5 s wait gave an OOM on llama's reload). Reads that name a model (`/metrics?model=`, …) never load it (`autoload=false` added). The fair-queue rules below are unchanged.

## Rules
| What | Rule |
|---|---|
| Slots | never more requests to a model than its `parallel` in `Llama-Cpp/models.ini` (aliases count as their model); llama batches them |
| Model switch | the loaded model keeps taking requests while it has some; a request for another model that waited `MAX_WAIT_S` (300 s) stops new admissions; running answers finish (never cut), then the model with the longest-waiting request loads |
| Per user | while others wait, one user holds at most `USER_CAP` (2) of 3 slots; free slots go round robin (least recently served first) |
| Priority | interactive first; background only while no chat waits, never in the last free slot (`BACKGROUND_RESERVE` 1) |
| Queued | POSTs whose JSON has a `model` from models.ini; everything else (GET `/models`, `/slots`, `/metrics`, `/health`) passes straight through |

## Image hard block: change the rules
Rules in `llama-queue/src/imageblock.rs`, function `check_parts` (end of file); everything else is word lists (`word*` = starts with).

| Rule | Blocks when | Lists |
|---|---|---|
| Minors (never relaxed) | minor word or age < 18, together with a sexual word; or any `MINOR_ALONE` word | `MINOR`, `MINOR_ALONE`, `SEXUAL` |
| Real people | named person, `REAL` word or any photo edit, together with a sexual or compromising word | `REAL`, `SURNAMES`, `FIRST_NAMES`, `SINGLE_NAMES`, `SEXUAL`, `COMPROMISING` |
| Negative prompt | clothing there = undress, adult words there = younger | `CLOTHING`, `ADULT` |

Steps (Claude: ask the owner for root on ai-server first):
1. `fastpi, ~/HomeLab-AI-Server/Docker/Llama-Queue/llama-queue:` edit the list or `check_parts`, add a test to `tests/imageblock.rs` (one prompt that must pass, one that must stay blocked), run `cargo test` → all `ok`.
2. `fastpi, ~/HomeLab-AI-Server:` `rsync -a Docker/Llama-Queue/ ai-server:HomeLab-AI-Server/Docker/Llama-Queue/` (wakes ai-server; no `--delete`).
3. `fastpi, ~:` `ssh ai-server 'cd ~/HomeLab-AI-Server/Docker/Llama-Queue && sudo docker build --network host -t llama-queue:1.3.0 llama-queue && sudo docker compose up -d'` → the build runs the tests again; a failing test keeps the old version running.
4. `ssh ai-server 'sudo docker ps | grep llama-queue'` → `Up … (healthy)`; try the prompt in the chat; refusals show as counts in `sudo ai-ops logs llama-queue` (`image request refused (minor|person)`, no prompt text).
5. `git -C ~/HomeLab-AI-Server commit -m "Llama-Queue: <what changed>" -- Docker/Llama-Queue`

## Who is who
| Client | Class | User |
|---|---|---|
| Open WebUI (`.11`) | interactive | `X-OpenWebUI-User-Email` (`ENABLE_FORWARD_USER_INFO_HEADERS`) |
| Coding API via TLS proxy (`.30`) | interactive | bearer key + client certificate CN (`X-Queue-Client`, set by nginx); `X-Queue-User` ignored |
| Scripts on the host (`TRUSTED_PEERS`: bridge gateways) | background | `X-Queue-User`, else the peer |
| Bench proxies and other peers on `ai` | background | the peer |
| Models in `BACKGROUND_MODELS` (Flash-Next planner = 🎯 precise, Laguna) | background | as above |

Header `X-Queue-Class: background` lowers any request (e.g. a coding agent run overnight); `interactive` counts only from the host. The bearer key and the body size (`MAX_BODY_MB`, 16 MiB; from `Content-Length` before reading) are checked before any body byte is read: `401`/`413`. Identities live only as a hash (random key per start) in RAM; `X-OpenWebUI-*`, `X-Queue-*`, `X-Authentik-*` never reach llama; no request is logged.

## Pill
`/queue/status` (counts) and `/queue/mine` (header `X-Queue-Viewer`: one person's place, rough wait) answer only ai-status (`STATUS_PEERS`). ai-status adds `mine` for the signed-in viewer (`X-authentik-email` from Traefik) → pill `⏳ you're #2, ~1 min`.

## Fail closed
Queue down: Open WebUI shows a connection error, the coding API a 502. There is no path to llama without it.

## Run
| Task | Command (ai-server, `~/HomeLab-AI-Server/Docker/Llama-Queue`) |
|---|---|
| Deploy | `sudo docker build --network host -t llama-queue:1.3.0 llama-queue && sudo docker compose up -d` (unit + proxy tests gate the build; the build fetches crates) |
| Tests on fastpi | `cargo test` in `llama-queue/` |
| Load tests (pass criteria) | `bash test-load.sh [alternate\|background\|starve\|image\|all]` (needs the AI to itself, ~10 min; `image`: running chat + image + chat during it, no OOM, no cut answer, 2026-12-17 ok) |
| Rollback, quick | `bash rollback.sh` (llama back on `ai` at `.10`, model stays loaded) |
| Rollback, lasting | revert the commits on fastpi, rsync, `sudo docker compose up -d` in `Docker/Llama-Cpp` |

Start order on a fresh host: `Llama-Cpp` (creates network `llama`), then `Llama-Queue` (creates `ai`), then the rest.
