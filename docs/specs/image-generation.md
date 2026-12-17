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
