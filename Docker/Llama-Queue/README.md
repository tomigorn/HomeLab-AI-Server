# Llama-Queue

Fair queue in front of the llama.cpp router (spec `docs/specs/fair-queue.md`). Rust, on network `ai` at llama's old address and on a loopback port on the host; llama itself is only on the internal network `llama` (`172.30.11.10`), so nothing reaches it past the queue.

Version 1.4.0 (2026-12-17; 1.4.0: the hard-block word lists are private and loaded at start) also holds the image gate for ComfyUI (`src/gate.rs`, `src/imageblock.rs`; [Docker/ComfyUI](../ComfyUI/README.md), spec `docs/specs/image-generation.md`): an image job is the model `image` (a switch like any other: running answers finish), llama is unloaded before it, and after ComfyUI's `/free` the card goes back only once ComfyUI holds < 1 GiB (`/system_stats`, at most 60 s; 1.3.0, the fixed 1.5 s wait gave an OOM on llama's reload). Reads that name a model (`/metrics?model=`, …) never load it (`autoload=false` added). The fair-queue rules below are unchanged.

## Rules
| What | Rule |
|---|---|
| Slots | never more requests to a model than its `parallel` in `Llama-Cpp/models.ini` (aliases count as their model); llama batches them |
| Model switch | the loaded model keeps taking requests while it has some; a request for another model that waited `MAX_WAIT_S` (300 s) stops new admissions; running answers finish (never cut), then the model with the longest-waiting request loads |
| Per user | while others wait, one user holds at most `USER_CAP` (2) of 3 slots; free slots go round robin (least recently served first) |
| Priority | interactive first; background only while no chat waits, never in the last free slot (`BACKGROUND_RESERVE` 1) |
| Queued | POSTs whose JSON has a `model` from models.ini; everything else (GET `/models`, `/slots`, `/metrics`, `/health`) passes straight through |

## Image hard block: change the rules
Logic in `llama-queue/src/imageblock.rs` (`Rules::check_parts`); the word lists are private (owner 2026-12-17: never in git). Sample with invented words: `llama-queue/imageblock.example.toml` (format, `word*` = starts with).

| Rule | Blocks when | Lists |
|---|---|---|
| Never relaxed | a word from `minor` (or an age in that range) together with one from `sexual`; or any `minor_alone` word | `minor`, `minor_alone`, `sexual` |
| Real people | named person, `real` word or any photo edit, together with a sexual or compromising word | `real`, `surnames`, `first_names`, `single_names`, `sexual`, `compromising` |
| Negative prompt | clothing there = undress, adult words there = younger | `clothing`, `adult` |

| File | Where | Mode |
|---|---|---|
| Real lists `imageblock.toml` | fastpi `Docker/Llama-Queue/secrets/` (gitignored); ai-server `/etc/llama-queue/` (bind mount ro, `IMAGEBLOCK_RULES_DIR`) | `root:ai 0640`, dir `0750` |
| Real cases `imageblock-cases.toml` | fastpi and ai-server `Docker/Llama-Queue/secrets/` | `600` |

Empty lists load and block nothing (logged at start: `image hard block: some lists are empty`). Fail closed: file missing, unreadable, not valid or a list missing → every image request `403` (`"block":"no_rules"`), chat unaffected; logged once at start (`image hard block: rules not loaded`).

Steps (Claude: ask the owner for root on ai-server first):
1. `fastpi, ~/HomeLab-AI-Server/Docker/Llama-Queue:` edit `secrets/imageblock.toml` (or `check_parts`), add a case to `secrets/imageblock-cases.toml` (one text that must pass, one that must stay blocked); logic changes also get a test with sample words in `llama-queue/tests/imageblock.rs`.
2. Same folder: `cd llama-queue && IMAGEBLOCK_RULES=../secrets/imageblock.toml IMAGEBLOCK_CASES=../secrets/imageblock-cases.toml IMAGEBLOCK_REQUIRE_PRIVATE=1 cargo test` → all `ok` (`… private image-block cases ok`; while a list is empty the private cases are skipped, as they are written for full lists).
3. `fastpi, ~/HomeLab-AI-Server:` `rsync -a --exclude target Docker/Llama-Queue/ ai@ai-server:HomeLab-AI-Server/Docker/Llama-Queue/` (wakes ai-server; no `--delete`; copies `secrets/`).
4. `fastpi, ~:` `ssh ai-server 'cd ~/HomeLab-AI-Server/Docker/Llama-Queue && sudo install -d -m 0750 -o root -g ai /etc/llama-queue && sudo install -m 0640 -o root -g ai secrets/imageblock.toml /etc/llama-queue/imageblock.toml && sudo docker build --network host --no-cache-filter test --secret id=imageblock_rules,src=/etc/llama-queue/imageblock.toml --secret id=imageblock_cases,src=secrets/imageblock-cases.toml -t llama-queue:1.4.0 llama-queue && sudo docker compose up -d --force-recreate'` → the build runs all tests incl. the private cases (build secrets, in no image layer; `--no-cache-filter test` reruns them when only the lists changed); a failing test keeps the old version running. The lists are read at start only: `--force-recreate`.
5. `ssh ai-server 'sudo docker ps | grep llama-queue'` → `Up … (healthy)`; no `rules not loaded` in `sudo ai-ops logs llama-queue`; try the prompt in the chat; refusals show as counts (`image request refused (minor|person)`, no prompt text).
6. Commit only code and the sample: `git -C ~/HomeLab-AI-Server commit -m "Llama-Queue: <what changed>" -- Docker/Llama-Queue` (`secrets/` is ignored).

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
| Deploy | as in "Image hard block" step 4 (unit, proxy and private hard-block tests gate the build; the build fetches crates) |
| Tests on fastpi | `cargo test` in `llama-queue/` (sample lists); with the private cases: "Image hard block" step 2 |
| Load tests (pass criteria) | `bash test-load.sh [alternate\|background\|starve\|image\|all]` (needs the AI to itself, ~10 min; `image`: running chat + image + chat during it, no OOM, no cut answer, 2026-12-17 ok) |
| Rollback, quick | `bash rollback.sh` (llama back on `ai` at `.10`, model stays loaded) |
| Rollback, lasting | revert the commits on fastpi, rsync, `sudo docker compose up -d` in `Docker/Llama-Cpp` |

Start order on a fresh host: `Llama-Cpp` (creates network `llama`), then `Llama-Queue` (creates `ai`), then the rest.
