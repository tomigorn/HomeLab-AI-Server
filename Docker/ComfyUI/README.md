# ComfyUI

Image generation and editing for the chat (spec `docs/specs/image-generation.md`). ComfyUI from a pinned release, no custom nodes, reachable only through the image gate in `Docker/Llama-Queue` (hard block, then the GPU in turns with llama). Live since 2026-12-17, owner-only in Open WebUI.

## How it fits
| Part | What |
|---|---|
| `comfyui` (`comfyui:v0.49.2`, `image/Dockerfile`: python 3.12 slim, torch 2.14.1 cu130, gcc for Triton's run-time kernels) | only on the internal network `comfy` (`172.30.12.0/24`: ComfyUI `.10`, queue `.2`): no route out, no published port, not on `ai`. uid 10001, `cap_drop: ALL`, `no-new-privileges`, read-only root, `--offline --disable-all-custom-nodes --disable-metadata --disable-assets`, DB in memory, previews off, `--disable-dynamic-vram` (classic loading: 25 instead of 45 s per image) |
| Weights | `/srv/models/comfyui` (public weights, read-only), 90 GB disk space (SSD), downloaded once on the host by `models.sh` (`models.lst`: pinned revisions + sha256) |
| RAM only | tmpfs `/work` (inputs, outputs, temp, 4 GB), `/tmp`, `/triton` (Triton's kernel cache: the only writable place that may execute). Open WebUI copies each result into its encrypted volume and links it to the chat; timer `ai-comfy-cleanup` (`cleanup/`, every minute, only while ComfyUI is idle) then removes inputs, outputs and temp files older than 2 min and the job history with the prompts |
| Warm start (`warm/`, `sudo bash warm/install.sh`) | `ai-picture-warm.service` reads the assistant's picture models into the page cache 150 s after boot, idle priority: the first picture does not wait for the SSD |
| Image gate (`Docker/Llama-Queue/src/gate.rs`, in the queue container) | Open WebUI's ComfyUI connection (`comfyui-local`, bearer = the llama key). `POST /prompt`: hard block → queued as model `image` (a model switch: running answers finish) → llama unloaded → ComfyUI runs → `/free`, then waits until torch holds < 1 GiB → next chat reloads llama. Allow-list: `/prompt`, `/upload/image`, `/history/<own job>`, `/view` (own outputs), `/ws`, `/object_info`, `/image/check` |
| Open WebUI | presets **🎨 Image** / **🎨 Image ⚠️ UNCENSORED** (owner only) with the actions 🎨 Generate, 🔁 Improve (review round) and ✏️ Change; the chat AI picks the model per image; README "Open WebUI", row Images |
| Model choice | `models.json` (files, workflow, node mapping, license, measured speed, `guide` and `choose` per task) + `workflows/*.json` (ComfyUI API format) + `prompting/*.md` (guides for the chat AI, review checklist); `ai-image-model` (below) sets the defaults and loads all installed models as the chat AI's choice |
| GPU power | `scripts/gpu-power/gpu-power-limit.service`: 150 W at boot (default 170 W; after the 2026-12-17 reset under image load) |

## Models (measured 2026-12-17, RTX 3060 at 150 W, docs/benchmarks.md section 9)
| Name | Task | License | Per image in the chat | Wh per image | In use |
|---|---|---|---|---|---|
| `flux2-klein-4b` | generate, edit | Apache 2.0 | 25 s / 32 s | 1.2 / 1.3 | default for generate (owner's pick); the AI picks it for edits that restyle the whole image |
| `z-image-turbo` | generate | Apache 2.0 | ~45 s (2026-12-23) | – | the assistant's painter (`functions/picture.py`) |
| `chroma1-hd` | generate | Apache 2.0, no safety alignment | 163 s | 11.3 | picked by the AI for art styles FLUX cannot do |
| `qwen-image-edit-2511` | edit (fp8mixed + Lightning 8 steps) | Apache 2.0 | 92 s, 135 s with a second photo (2026-12-23) | – | default for edit (owner's pick) |
| `sam3.1_multiplex` | outlines a person or thing (3 s) | SAM License | – | – | swaps in `functions/picture.py`: the old person is cut out, only that gap is painted |

## Switch the image model
Owner manual. Every step: where, command, what you should see. Tab completion: `ai-image-model <Tab>`.

**1. See what is installed and in use**

`ai-server (ssh ai-server-direct), user ai, any folder:`
```sh
sudo ai-image-model list
```
Expected:
```
TASK      NAME                   LICENSE    INSTALLED  MEASURED (3060)          IN USE
generate  chroma1-hd             Apache 2.0 yes        163 s/image, 11.3 Wh
generate  flux2-klein-4b         Apache 2.0 yes        25 s/image, 1.2 Wh       ✓
edit      flux2-klein-4b         Apache 2.0 yes        32 s/edit, 1.3 Wh
edit      qwen-image-edit-2511   Apache 2.0 yes        61 s/edit, 4.3 Wh        ✓
```

**2. Switch** (`generate` = new pictures, `edit` = changing uploaded photos)
```sh
sudo ai-image-model set generate chroma1-hd
```
Expected (real run 2026-12-17; nothing restarts, the chat keeps working, the test picture waits for the GPU like a chat):
```
Switching generate: flux2-klein-4b -> chroma1-hd (Open WebUI setting; nothing restarts, ComfyUI loads the model with the next image)
Test image (generate, waits for the GPU like a chat)...
✓ chroma1-hd now makes new images (test image 258.5 s).
```
When the test picture fails, the old model stays (real run with a broken workflow):
```
✗ test image failed: test generate failed: 400: Something went wrong :/
rolled back: flux2-klein-4b makes new images again. Check: sudo docker logs --tail 50 comfyui
```

**3. Back to the picks**
```sh
sudo ai-image-model set generate flux2-klein-4b
sudo ai-image-model set edit qwen-image-edit-2511
```

**4. Check without switching:** `sudo ai-image-model show` (models in use), `sudo ai-image-model test generate|edit` (one test picture).

**Which model makes an image:** the chat AI picks one per image from every installed model (`model:` line in the prompt block), by the `choose` text of each task in `models.json` and the guides; `set` only sets the default (a block without a valid model line, and the model named first in the chat AI's list). The reviewer (🔁 Improve) may switch to another model for the next try. Each image shows the model that made it. After editing `choose` texts: `sudo ai-image-model refresh`.

**5. Prompting guides:** each model has a guide for the chat AI in `prompting/<model>.<task>.md` (how to prompt it, whether the negative prompt is used), plus `prompting/review.md`, the reviewer's checklist (AI giveaways, plausibility, accuracy to the request). `set` loads them with the model; after editing them: `sudo ai-image-model refresh` (nothing restarts). The 🎨 Generate tooltip names the models in use.

**6. Review rounds:** 🔁 Improve under an image: the chat AI looks at the last image, writes a short review (score, problems) and, unless it is good enough, an improved prompt and one new image. Automatic rounds after every 🎨 Generate: Open WebUI → Admin → Functions → 🎨 Generate → ⚙️ Valves → `review_rounds` (0 = off, at most 3; each round is one more image, about 4 min with chroma1-hd, 1 min with flux2-klein-4b). The other valves are written by `ai-image-model`.

A model that is not downloaded is refused with the download command. A new model: its files in `models.lst`, an entry in `models.json` (with `guide` per task), a workflow in `workflows/`, a guide in `prompting/`, then `sudo bash models.sh`.

## Run
| Task | Where, command |
|---|---|
| Download models (once; the host has egress, containers do not) | ai-server, `~/HomeLab-AI-Server/Docker/ComfyUI`: `sudo bash models.sh` |
| Build and start | same folder: `sudo docker build --network host -t comfyui:v0.49.2 image && sudo docker compose up -d` (start order: `Llama-Cpp`, `ComfyUI` (creates `comfy`), `Llama-Queue`, the rest) |
| Install the switch command | same folder: `sudo bash install-cli.sh` (builds `ai-image-model/`, tests gate the build; bash completion to `/etc/bash_completion.d/`) |
| Install the cleanup timer (every minute: once ComfyUI is idle, inputs, outputs and temp files older than 2 min and the job history with the prompts are removed; Open WebUI keeps its own copy) | same folder: `bash cleanup/install.sh`; log `journalctl -u ai-comfy-cleanup` (counts only) |
| GPU limit (once) | ai-server: `sudo install -m 0644 ~/HomeLab-AI-Server/scripts/gpu-power/gpu-power-limit.service /etc/systemd/system/ && sudo systemctl enable --now gpu-power-limit.service`; check `nvidia-smi -q -d POWER` (Current Power Limit 150 W) |

## Tests
| Test | Where, command | Result 2026-12-17 |
|---|---|---|
| CLI unit tests | fastpi: `cargo test` in `ai-image-model/` | 6 pass |
| No egress (capture on the `comfy` bridge + connect attempts from inside) | ai-server, this folder: `sudo bash egress-check.sh 100` while a picture is made | 0 packets out, no default route |
| GPU hand-over (chat + image, no OOM, no cut answer) | ai-server: `bash ~/HomeLab-AI-Server/Docker/Llama-Queue/test-load.sh image` | 2 runs ok |
| Chat flow, refusal, delete + raw scan | fastpi, `~/HomeLab-AI-Server`: `bash Docker/Open-WebUI/functions/image_test.sh` (GPU, ~2 min) | all ok |
| Owner only (canary sees no preset, image API 403) | fastpi, `~/HomeLab-AI-Server`: `bash Docker/ComfyUI/browser-test/canary.sh` (one login; canary gets `ai-users`, stripped and disabled after) | all ok |
| Bake-off (samples, timings, power) | ai-server: `bash scripts/bench/image-bakeoff/step.sh sources|generate|edit [model]` (logger `supervise.sh`), fastpi: `pickpage.py` | docs/benchmarks.md section 9 |

## After an update
- ComfyUI release: change `COMFY_VERSION` in `.env`, rebuild, then `sudo ai-image-model test generate` and `test edit`.
- Open WebUI update: `bash Docker/_global/scripts/post-update-check.sh Open-WebUI` checks the image hooks (`images.*`); fix with `sudo ai-image-model set …` and `bash Docker/Open-WebUI/functions/install.sh`.
