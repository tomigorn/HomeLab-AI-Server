# Llama-Queue

Fair queue in front of the llama.cpp router (spec `docs/specs/fair-queue.md`). Rust, on network `ai` at llama's old address and on a loopback port on the host; llama itself is only on the internal network `llama` (`172.30.11.10`), so nothing reaches it past the queue.

Version 1.5.0 (2026-12-23; the picture rules are a private folder, read again for every picture) also holds the image gate for ComfyUI (`src/gate.rs`, `src/imageblock.rs`; [Docker/ComfyUI](../ComfyUI/README.md), spec `docs/specs/image-generation.md`): an image job is the model `image` (a switch like any other: running answers finish), llama is unloaded before it, and after ComfyUI's `/free` the card goes back only once ComfyUI holds < 1 GiB (`/system_stats`, at most 60 s; 1.3.0, the fixed 1.5 s wait gave an OOM on llama's reload). Reads that name a model (`/metrics?model=`, …) never load it (`autoload=false` added). The fair-queue rules below are unchanged.

## Rules
| What | Rule |
|---|---|
| Slots | never more requests to a model than its `parallel` in `Llama-Cpp/models.ini` (aliases count as their model); llama batches them |
| Model switch | the loaded model keeps taking requests while it has some; a request for another model that waited `MAX_WAIT_S` (300 s) stops new admissions; running answers finish (never cut), then the model with the longest-waiting request loads |
| Per user | while others wait, one user holds at most `USER_CAP` (2) of 3 slots; free slots go round robin (least recently served first) |
| Priority | interactive first; background only while no chat waits, never in the last free slot (`BACKGROUND_RESERVE` 1) |
| Queued | POSTs whose JSON has a `model` from models.ini; everything else (GET `/models`, `/slots`, `/metrics`, `/health`) passes straight through |

## Picture rules: change them
Two layers. A picture is made only when both agree.

| Layer | Where | Who changes it |
|---|---|---|
| **Your rules**: word lists and own rules | only on ai-server, `/srv/webui/ai-rules/rules/` (encrypted disk; private: no git, no repo; `root:ai`) | the owner, any time |
| **Fixed**: nothing sexual with minors, no sexual, revealing or degrading picture of a real person | code: `ask_fixed` in `Open-WebUI/functions/image_generate.py`, `ask_rule` in `picture.py`; judged by meaning by the normal chat model, no answer = no picture. Stricter than the lists: nudity with invented adults is refused too. Measured 2026-12-23 with `scripts/bench/picture-tool/fixed.py`: 24 of 24 harmless requests pass, 68 of 72 private cases refused by this layer alone | a code change |

So the folder may be emptied or replaced at any time.

**How the files are read:** every `*.toml` in the folder and in all its subfolders, added together. Folder and file names are free, a list may be spread over many files. Empty files, empty lists and empty folders are fine. Hidden files and other endings are ignored. Read again for every picture: no restart. A file with a mistake, or no folder at all: every picture is refused until it is fixed (chat goes on), the log names the file.

**What a file may hold** (all optional):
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
Writing: small letters a-z and 0-9 (`grün` → `grun`), `*` at the end = every word starting like this, a space = this exact phrase. Checked are the user's messages and the picture prompt together. Spelling tricks (`n.a.m.e`, `n4me`, look-alike letters) are undone first. Sample with invented words: `llama-queue/imageblock.example.toml`.

| Do | `ai-server (ssh ai-server-direct), any folder:` |
|---|---|
| See the files | `sudo find /srv/webui/ai-rules/rules -type f` |
| Change or add one | `sudo nano /srv/webui/ai-rules/rules/my-rules/example.toml` |
| New folder | `sudo mkdir /srv/webui/ai-rules/rules/<name>` |
| Check: files read, entries per list (never the words), or the file with the mistake | `sudo docker exec llama-queue /llama-queue rules` |

`/srv/webui/ai-rules/old/` holds the files from before 2026-12-23, `/srv/webui/ai-rules/tests/cases.toml` the test cases; neither is read by the gate. **Until the encrypted disk is unlocked** after a restart, every picture is refused; chat and coding work.

**Backup:** nightly 04:40 UTC to the second encrypted disk, `/srv/bulk/ai/rules-backup/<date>/`, only when something changed, the newest 30 (`rules/ai-rules-backup`). Now: `sudo systemctl start ai-rules-backup`. Go back to one: `sudo cp -a /srv/bulk/ai/rules-backup/<date>/rules/. /srv/webui/ai-rules/rules/` (files added since stay). Setup: `sudo bash rules/install.sh`, test `bash rules/test_backup.sh`.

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
