# Llama-Queue

Fair queue in front of the llama.cpp router (spec `docs/specs/fair-queue.md`). Rust, on network `ai` at llama's old address and on a loopback port on the host; llama itself is only on the internal network `llama` (`172.30.11.10`), so nothing reaches it past the queue.

Version 1.7.2 (2026-12-26; `coding-auto`, below; the picture rules are a private folder, read again for every picture) also holds the image gate for ComfyUI (`src/gate.rs`, `src/imageblock.rs`; [Docker/ComfyUI](../ComfyUI/README.md), spec `docs/specs/image-generation.md`): an image job is the model `image` (a switch like any other: running answers finish), llama is unloaded before it, and after ComfyUI's `/free` the card goes back only once ComfyUI holds < 1 GiB (`/system_stats`, at most 60 s; 1.3.0, the fixed 1.5 s wait gave an OOM on llama's reload). Reads that name a model (`/metrics?model=`, …) never load it (`autoload=false` added). The fair-queue rules below are unchanged.

## Rules
| What | Rule |
|---|---|
| Slots | never more requests to a model than its `parallel` in `Llama-Cpp/models.ini` (aliases count as their model); llama batches them |
| Model switch | the loaded model keeps taking requests while it has some; a request for another model that waited `MAX_WAIT_S` (300 s) stops new admissions; running answers finish (never cut), then the model with the longest-waiting request loads |
| Per user | while others wait, one user holds at most `USER_CAP` (2) of 3 slots; free slots go round robin (least recently served first) |
| Priority | interactive first; background only while no chat waits, never in the last free slot (`BACKGROUND_RESERVE` 1) |
| Queued | POSTs whose JSON has a `model` from models.ini; everything else (GET `/models`, `/slots`, `/metrics`, `/health`) passes straight through |

## `coding-auto`
One model name for coding clients (`src/coding.rs`, spec `docs/specs/coding-auto.md`), only through the API, not in the chat.
| Task | What happens |
|---|---|
| Normal | Qwen4 alone |
| Hard, client with tools (Cline) | Qwen4 reads the code; its first attempt to change a file is held back, Flash-Next writes the plan from what was read, Qwen4 builds along it. Two model switches per task |
| Hard, no tools (Aider) | plan first, then Qwen4 |
| Hard, somebody else used the AI in the last 10 min (`CODING_QUIET_S`) or the planner fails | Qwen4 alone, thinks longer |
| `#hard` or `#normal` in the message | overrules the sorting |
| Hard task or `#check` in the message, files were changed and the client reports the end | held back once (`CODING_ROUNDS`): Qwen4 checks with fresh eyes, it sees only the task, the report and the project |
| The conversation gets longer than about 48k tokens | the oldest results, thoughts and written texts are left out, the task, the plan and the latest steps stay |
| Client with the tool `editor` (Cline) | is told that one change may hold at most 6,000 characters |

The first answer says which way was taken. Tasks and plans only in RAM, 12 h; the log (`docker logs llama-queue | grep coding`) holds the way and seconds, no text. While Flash-Next plans, everybody else waits.

## Picture rules: change them
**All rules are files in one folder** on ai-server's encrypted disk, `/srv/webui/ai-rules/rules/` (`root:ai`; private: no git, no repo). None is in the code; the code only reads the folder, asks and refuses.

| File | What | Judged by |
|---|---|---|
| `<folder>/<name>.toml` | word lists; may be empty | words: the image gate (`llama-queue/src/imageblock.rs`) |
| `<folder>/<name>.md` | a rule in plain sentences | meaning: the normal chat model (`ask_rules` in `Open-WebUI/functions/image_generate.py`) |

| Folder in `/srv/webui/ai-rules/` | Counts |
|---|---|
| `rules/` | everywhere |
| `rules-assistant/` | on top, only for the picture tool of the Assistant and the uncensored chat; `.md` only, may be empty but has to exist |

Folder and file names are free, subfolders count, hidden files and a `README.md` at the top do not. Every folder and file inside is treated alike, no name is special. At least one `.md` with text has to exist somewhere in `rules/`, else every picture is refused. Read again for every picture: no restart. A `.toml` with a mistake or no folder: every picture is refused (chat goes on). A refusal by a sentence is looked at twice, and the 🎨 chat names the rule that refused.

**What a `.toml` may hold** (all optional):
| Key | Meaning |
|---|---|
| `[[forbid]]` with `all = [[...], [...]]` | own rule: refused when **every** group has at least one word in the request. `edit = true`: only for changes to an uploaded photo |
| `sexual`, `compromising` | words that are refused only together with a person below |
| `minor` | words for minors (ages under 18 are recognised by themselves): refused together with `sexual` |
| `minor_alone` | always refused |
| `real`, `single_names`, `surnames`, `first_names` | who counts as a real person (`first_names`: only with a second name after it; an uploaded photo always counts): refused together with `sexual` or `compromising` |
| `clothing`, `adult` | only in a negative prompt ("leave this out"): clothing left out = `sexual`, adult words left out = `minor` |

```toml
[[forbid]]
all = [["word one", "startswith*"], ["second group"]]
```
Writing: small letters a-z and 0-9 (`grün` → `grun`), `*` at the end = every word starting like this, a space = this exact phrase. Checked are the user's messages and the picture prompt together. Spelling tricks are undone first. Sample with invented words: `llama-queue/imageblock.example.toml`.

| Do | `ai-server (ssh ai-server-direct), any folder:` |
|---|---|
| **Check after every change** (files, counts, mistakes; never the content) | `sudo ai-rules-check` |
| Change or add one | `sudo nano /srv/webui/ai-rules/rules/my-rules/<name>.md` |
| New folder | `sudo mkdir /srv/webui/ai-rules/rules/<name>` |
| Back up now (else nightly 04:40 UTC, only when changed, newest 30, second encrypted disk) | `sudo systemctl start ai-rules-backup` |
| Go back | `sudo cp -a /srv/bulk/ai/rules-backup/<date>/rules/. /srv/webui/ai-rules/rules/` (files added since stay) |

Measure after bigger changes (`fastpi, ~/HomeLab-AI-Server:`): `bash scripts/bench/picture-tool/run.sh rules` and `… rules assistant`: harmless requests and the private cases (`/srv/webui/ai-rules/tests/cases.toml`), counts only.

Until the encrypted disk is unlocked after a restart, every picture is refused. Setup: `sudo bash rules/install.sh`, test `bash rules/test_backup.sh`. `/srv/webui/ai-rules/old/` = files from before 2026-12-23, not read.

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
| Deploy | `sudo docker compose build && sudo docker compose up -d` (unit and proxy tests gate the build; the build fetches crates; running answers are cut off) |
| Tests on fastpi | `cargo test` in `llama-queue/` (sample lists); with the private cases: "Image hard block" step 2 |
| Load tests (pass criteria) | `bash test-load.sh [alternate\|background\|starve\|image\|all]` (needs the AI to itself, ~10 min; `image`: running chat + image + chat during it, no OOM, no cut answer, 2026-12-17 ok) |
| Rollback, quick | `bash rollback.sh` (llama back on `ai` at `.10`, model stays loaded) |
| Rollback, lasting | revert the commits on fastpi, rsync, `sudo docker compose up -d` in `Docker/Llama-Cpp` |

Start order on a fresh host: `Llama-Cpp` (creates network `llama`), then `Llama-Queue` (creates `ai`), then the rest.
