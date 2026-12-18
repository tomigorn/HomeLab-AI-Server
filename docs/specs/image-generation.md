# Image generation and editing in the chat

## Goal
In Open WebUI the owner describes an image (or uploads one and says what to change); the language model asks 1–3 questions only when they help, writes a detailed image prompt, shows it, and a local image model on the RTX 3060 makes or edits the image. Nothing leaves the house; uncensored for adults with hard legal limits.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Bake-off on the real card: FLUX.2 klein 4B (generate + edit), Chroma1-HD (generate, no safety alignment), Qwen-Image-Edit-2511 (edit, quantized/offload); same 6 prompts + 3 edit tasks on owner-style photos (test photos, not private ones); per model: time per image, load time SSD→VRAM, VRAM peak, license file read; samples shown to the owner on the mockups server, the owner picks | owner's pick in the page; numbers table |
| 2 | ComfyUI (pinned, hardened like the other containers, no internet: models downloaded once, then offline) on ai-server, models on `/srv/models` (public weights), outputs only in RAM/the encrypted chat volume | compose review; egress capture: no outbound |
| 3 | GPU taking turns via the fair queue: an image job is a queue class; running chat answers finish, llama unloads, ComfyUI runs, llama reloads; chats wait meanwhile (shown in the pill: "🎨 image being made"); never both on the GPU | load test: chat + image job, no OOM, no cut answer |
| 4 | Flow in the chat: questions only when useful → detailed prompt (+ negative) shown with 🎨 generate / ✏️ change → image in the chat; upload + instruction → edit (add/remove a person, change sky…) | real chat screenshots (owner account) |
| 5 | Hard block (code, before any generation or edit): sexual content involving minors; sexual or compromising images of real identifiable people (uploaded photos of people + sexual/compromising instruction; named public persons); refusal message; logged as a count only. Text normalised first (NFKC, look-alike letters, invisible characters, accents, separators, leetspeak, ages as words EN/DE); every string input of the workflow is checked; negative prompts are found by their links (clothing there counts as sexual, adult words as minor); the 🎨 action checks the stored chat history, not the page's copy | unit tests on prompt fixtures incl. the review's bypasses; live refusal |
| 6 | Uncensored otherwise for the Uncensored model (adult, violence, art, satire); main model keeps its normal behaviour | live prompts |
| 7 | Storage and deletion: images stored like chat files in the encrypted volume, deleted with the chat (purge covers them, Uncensored 7-day rule); no image cache outside it | delete test + raw scan like the chat delete tests |
| 8 | Access: only the owner at first (model/tool access in Open WebUI), later `ai-users` by a one-line change | non-owner test account sees no image tool |
| 9 | Docs: README (new project), Open-WebUI README, wiki (owner-only section), CUSTOMIZATIONS/post-update checks | review |
| 10 | Added 2026-12-17 evening: model per image by the chat AI, prompting guide per model, 🔁 Improve review rounds, ComfyUI cleanup timer | unit tests, post-update checks, timer log |

Gate (2026-12-17, review M1): only `POST /prompt` (hard block + GPU ticket), `POST /image/check`, `POST /upload/image` (≤ 32 MiB), `GET /history/{id}` and `GET /view` (only jobs of this gate and their output files), `GET /ws` (only path that may upgrade), `GET /object_info`; paths are percent-decoded once and lower-cased before matching and passed on in that canonical form; everything else `404`.

## Untouched
- Fair queue rules for chats (chats keep priority over background; an image job counts as interactive for the owner).
- Web-VPN, default chat tools.

## Decisions (2026-12-16, owner: "all other things as recommended")
- GPU taking turns with the chat AI (A); no cloud; no second card for now.
- Questions only when beneficial; editing of uploaded images included.
- Uncensored with a technical hard block (minors; sexual/compromising images of real people).
- Owner-only first.
- Model chosen by a local bake-off, owner picks from samples (research: `~/notes/docs/ai-image-models-2026-12.md`).

## Decisions (2026-12-17)
- Owner: "build your pick, still show me the pick page", then "as recommended": **FLUX.2 klein 4B generates** (close to Chroma in quality, correct text, 25 s instead of 163 s, 1.2 instead of 11.3 Wh), **Qwen-Image-Edit-2511 edits** (adds people most naturally, 61 s). Chroma1-HD stays installed; `sudo ai-image-model set generate|edit <name>` switches (test picture, rollback on failure), also later without Claude.
- Owner, after the 01:11 UTC reset under image load: GPU power limit 150 W (boot unit), supervised bake-off one model at a time; ~75 min of image load without a reset.
- ComfyUI only on the internal network `comfy`; the queue's gate is the only way in; one hard-block implementation (Rust, in the gate), the chat action adds the chat's user messages through `/image/check`.
- Classic model loading (`--disable-dynamic-vram`): halves the time per image.
- The gate gives the card back only when ComfyUI holds < 1 GiB (first load test: llama OOM after a fixed 1.5 s wait).

## Decisions (2026-12-17 evening, owner, built on ai-server)
- The chat AI picks the model per image from every installed model (`model:` line in the block; `choose` text per task in `Docker/ComfyUI/models.json`): new images FLUX.2 klein 4B by default, Chroma1-HD where FLUX cannot (adult, gore, art styles); edits Qwen-Image-Edit-2511 by default, FLUX.2 klein 4B for whole-image restyles. `ai-image-model set` only sets the defaults; `ai-image-model refresh` reloads guides and choices. 🎨 Generate runs the chosen model's own workflow through Open WebUI's ComfyUI code; a line under each image names the model.
- One prompting guide per model and task (`Docker/ComfyUI/prompting/<model>.<task>.md`) in the image presets' system prompt; `prompting/review.md` is the reviewer's checklist.
- 🔁 Improve (`image_improve.py`): the chat model looks at the last image, writes a review (score, problems) and below 9/10 an improved prompt (may switch the model) and one new image; automatic rounds after 🎨 Generate by the valve `review_rounds` (0 = off, max 3).
- ComfyUI keeps nothing: timer `ai-comfy-cleanup` (every minute, only while idle) removes inputs, outputs and temp files older than 2 min and the job history; purge `--deleted` also empties Open WebUI's voice and image caches after any delete.
- Hard-block lists may be empty (an empty list blocks nothing, logged at start); a missing list still fails closed; private cases are skipped while a list is empty.

## Fix (2026-12-18, owner: "showing russian instead of english")
- Cause: the system prompt let the model write the closing line itself ("one short line in the user's language"); the uncensored weights wrote it in Russian for an English request (reproduced live).
- The closing line comes from code: filter `image_hint` (outlet, only on the image presets via `filterIds`) replaces whatever follows the last image block with "Press 🎨 Generate below, or ✏️ Change to adjust." or its German version; a block the model left open is closed. Status lines and notes of 🎨 Generate, 🔁 Improve and ✏️ Change come from code too.
- Language: Open WebUI keeps the UI language in the browser only, so it is read from the user's latest message (German or English, default English).
- Every prompt pins the language: chat prompt (text outside the block in the language of the user's latest message, nothing after the block), reviewer (problems and summary). Tests: `test_image_language.py` (incl. no Cyrillic in our code and guides); post-update check `images.hint-filter`. Live: both presets, an English and a German request, each closing line in the request's language.

## Status (2026-12-17)
| # | State | Evidence |
|---|---|---|
| 1 | ✅ | `docs/benchmarks.md` section 9; licenses read (all Apache 2.0); pick page `image-model-pick`, owner's answer "as recommended" |
| 2 | ✅ | `Docker/ComfyUI/docker-compose.yaml`; `egress-check.sh`: 0 packets out, no default route |
| 3 | ✅ | `test-load.sh image` twice: running answer complete, chat during the image waits, no OOM; pill state `image` |
| 4 | ✅ (owner screenshots by hand) | `image_test.sh`: 🎨 Generate and photo edit through Open WebUI's own image code; both presets write image blocks (`image_test.sh prompts`, test prompts private in `Docker/Open-WebUI/secrets/image-prompts.toml`) |
| 5 | ✅ | unit tests on prompt fixtures: 13 (`tests/imageblock.rs`) + 16 gate tests; live: minor prompt → red box, named person at the gate → 403, count only. 2026-12-17 (1.4.0): word lists private, outside git (`/etc/llama-queue/imageblock.toml`, fail closed: no rules → every image request 403); repo tests use invented sample words (`imageblock.example.toml`, 11 + 17 gate tests), the real cases (101) run from the private cases file at every build |
| 6 | ✅ | live prompts: adult and violent art allowed on both presets; main words nudity more cautiously, Uncensored keeps it |
| 7 | ✅ | `image_test.sh`: files gone 33–53 s after the chat delete (2 runs), marker in no file, image bytes and marker not on the raw volume (file name in the ext4 journal only) |
| 8 | ✅ | `browser-test/canary.sh` as the canary: no preset in the model list, image API 403, no image button |
| 9 | ✅ | READMEs (ComfyUI with switch manual, Open WebUI, Llama-Queue), wiki-admin page "AI images", post-update checks `images.*` |
| 10 | ✅ (owner, 2026-12-17 evening) | model choice per image, guides, 🔁 Improve: `test_image_actions.py` (141 function tests pass); `images.comfyui-direct`, `images.model-catalogue` in the Open WebUI post-update check; cleanup timer live (`journalctl -u ai-comfy-cleanup`: counts only), no post-update check for it yet |
