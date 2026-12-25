# Service customizations (ai-server)

Everything changed on a service beyond its stock image. Add a row and its check in the same change that makes the customization. Same format as fastpi's `Docker/CUSTOMIZATIONS.md`.

| Run (ai-server, `~/HomeLab-AI-Server`) | Command |
|---|---|
| One project (name = compose dir) | `bash Docker/_global/scripts/post-update-check.sh <Project>` (also runs the container policy) |
| Everything | `bash Docker/_global/scripts/post-update-check.sh all` |
| Registry vs checks (fastpi) | `bash Docker/_global/tests/test_customizations.sh` |

- Checks: `Docker/_global/post-update.d/<Project>.sh`, one `check <id> <regex> "<actual>"` per id below; read-only, no secret, port or exit IP printed, never chat data.
- `update-project.sh` and the weekly `ai-update` run the project's file after an update and roll back when a check fails (README "Updates").

## AI-Status

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Own image: status for the usage pill and the idle watcher, only on network `ai` (no host port) | `AI-Status/ai-status/`, compose | `docker compose up -d --build` | `ai-status.state`: `/ai-status` JSON; `ai-status.activity`: `/activity` JSON; `ai-status.no-host-port` | a Rust or base-image change of the own build |

## ComfyUI

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Own image from a pinned ComfyUI release, no custom nodes, image runs as 10001 | `ComfyUI/image/`, `.env` `COMFY_VERSION` | `docker compose up -d --build` | `comfyui.image-pin`: running = compose | a new release changing the API the Open WebUI actions use |
| No way out: network `comfy` internal, no host port | compose `networks` | `docker compose up -d` | `comfyui.no-egress` → true; `comfyui.no-host-port` | the network recreated without `internal: true` |
| GPU capped at 150 W after the 2026-12-17 crash | `scripts/gpu-power/`, `gpu-power-limit.service` | `sudo systemctl restart gpu-power-limit` | `comfyui.gpu-power-limit` → 150.00 W | an NVIDIA driver update resetting the limit |
| ComfyUI keeps nothing: timer ai-comfy-cleanup runs `cleanup/cleanup.py` in the container every minute (idle only: inputs, outputs, temp older than 2 min, then the job history) | `ComfyUI/cleanup/`, `/etc/systemd/system/ai-comfy-cleanup.*` | `bash Docker/ComfyUI/cleanup/install.sh` | no check yet (gap); by hand: `journalctl -u ai-comfy-cleanup` shows counts | ComfyUI's `/queue` or `/history` API, the `/work` paths, `python` in the image |

## GPU-Exporter

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Own counter list (7 counters) | `GPU-Exporter/counters.csv` | `docker compose up -d` | `gpu-exporter.counters` → 7 | a DCGM release renaming fields |
| Loopback port only, read through the TLS proxy | `.env` `EXPORTER_PORT` | `docker compose up -d` | `gpu-exporter.loopback-only`; `gpu-exporter.image-pin` | |

## Llama-Cpp

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Router with presets, one GPU model at a time, bearer key, only on internal network `llama` | `Llama-Cpp/models.ini`, `secrets/api-keys`, compose | `docker compose up -d` | `llama-cpp.router-presets`: router lists every models.ini section; `llama-cpp.auth` → 401 without key; `llama-cpp.internal-only`; `llama-cpp.image-pin` | a llama.cpp minor changing router or preset keys (re-benchmark: never automatic) |

## Llama-Queue

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Fair queue holds the API on 127.0.0.1:8080, bearer key | own image `Llama-Queue/llama-queue/`, `.env` `API_PORT` | `docker compose up -d --build` | `llama-queue.loopback-only`; `llama-queue.auth` → 401; `llama-queue.image-pin` | the own build |
| Picture rules, private folder root:ai 2750, read again for every picture | `/srv/webui/ai-rules/rules/`, mount and backup units in `Docker/Llama-Queue/rules/` | `Docker/Llama-Queue/README.md` "Picture rules" | `llama-queue.rules-folder` → root:ai 2750; `llama-queue.rules-load` | a reinstall resetting the mode, a file with a mistake |

## Llama-Task

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| CPU-only title model (qwen3.5-2b), same key as the router | compose `command` | `docker compose up -d` | `llama-task.cpu-only` → 0 GPU layers; `llama-task.auth` → 401; `llama-task.image-pin` | llama.cpp renaming flags |

## Open-WebUI

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Activity feed hidden, served CSS = repo | `custom.css` | `docker compose up -d` | `activity.heading-id`, `css.served` | the start page markup |
| Usage pill | `Open-WebUI/loader.js`, AI-Status | `docker compose up -d` | `pill.loader-tag`, `pill.loader-served`, `pill.status-service` | index.html no longer loading `/static/loader.js` |
| Calmer chat page: uncensored note once and small, rare icons behind "…", short "+" menu | `Open-WebUI/custom.css`, `loader.js` | copied files, page reload | `calm.*` (class names in the build); look at a chat and the "+" menu on a phone | renamed classes: everything is shown again |
| Pictures in the chat: size, progress card, version strip, save, technology behind ⓘ | `Open-WebUI/loader.js`, `custom.css` | `rsync --inplace` both, copy into the served folder (README "Is the AI busy?") | `page.*`; `scripts/bench/chat-page/run.sh` shows the page with ready-made pictures | class names, the status line's words in `picture.py` |
| "Help" in the side menu → wiki `ai/guide.md` | `Open-WebUI/loader.js` | as above | `page.pinned-menu-items-list`; `scripts/bench/chat-page/run.sh` | the menu's markup |
| Entry names Chat, Uncensored chat, Uncensored image | `functions/assistant.py`, `chat_models.py`, `image_setup.py` | `bash functions/install.sh` | `test_chat_models.py` | – |
| Keep / Release buttons, only the fitting one shown | `functions/keep_chat.py`, `release_chat.py`, `custom.css` | `bash functions/install.sh` | `keepbtn.alert-colors`, `keepbtn.content-container`, `keepbtn.action-aria`, `keepbtn.message-id` | alert box colours, action button markup |
| Tool privacy filter wraps the chat's tools | `functions/tool_privacy.py` | `bash functions/install.sh` | `privacy.request-after-tools`, `privacy.updated-tool-function` | middleware order |
| Image actions on Open WebUI's own image code, ComfyUI via the queue's gate, users without the image button; 🎨 Generate runs the model the chat AI picked with its own workflow (catalogue in the valves of `image_generate`, written by `ai-image-model`), 🔁 Improve reviews it | `functions/image_generate.py`, `image_improve.py`, `image_change.py`, `image_hint.py`, `image_setup.py` | `sudo ai-image-model set …` / `refresh`, `bash functions/install.sh` | `images.functions`, `images.hint-filter`, `images.metadata-links-chat`, `images.comfyui-direct`, `images.connection-via-gate`, `images.workflows-kept`, `images.model-catalogue`, `images.users-no-button` | the images router API, `utils/images/comfyui.py` |
| Loopback port only, data on the LUKS file, version pinned by digest (DB migration: never automatic) | compose, `/srv/webui` (`open-webui-loop.service`) | README "Encryption" | `open-webui.loopback-only`, `open-webui.data-encrypted`, `open-webui.image-pin` | an image bump (one-way DB migration: by hand with the chat backup first) |
| Model picker: every entry has an info text, planner and unused model off in the chat only | Open WebUI DB, `Open-WebUI/functions/chat_models.py` | `bash Docker/Open-WebUI/functions/install.sh` (fastpi) | `open-webui.model-picker`: → `described, off: 2` | model table or API changes |
| Model picker: no "Set as default" (one default for everyone, `DEFAULT_MODELS`); the uncensored image entry has the red warning icon of the uncensored chat | config `ui.visibility` (users), `Open-WebUI/custom.css` (admins); `functions/chat_models.py`, `functions/image_setup.py` | `docker compose up -d`; `bash Docker/Open-WebUI/functions/install.sh` (fastpi) | `picker.set-default-class`, `css.served` | the picker's markup |
| Assistant (default for everyone): preset, tool `picture`, own safety rule, short line under the answer | Open WebUI DB; `functions/assistant.py`, `picture.py`, `answer_stats.py` | `bash Docker/Open-WebUI/functions/install.sh` (fastpi) | `open-webui.assistant`: → `default, for everyone`; `run.sh rule` → `RULE 15/15`, `run.sh route` | tool call or plugin loading changes, `run_comfy` in `image_generate.py` |

## TLS-Proxy

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Client certificates of our CA on every port | `TLS-Proxy/nginx.conf`, `secrets/` | `docker compose up -d` | `tls-proxy.nginx-conf`: served = repo; `tls-proxy.client-cert-required`: every port → 400 without a cert; `tls-proxy.image-pin` | nginx changing `ssl_verify_client` behaviour |

## Web-VPN

| Customization | Where | Reapply | Verify | Update can break |
|---|---|---|---|---|
| Search only through the tunnel, exit checked, fail closed | compose (`network_mode: service:gluetun`), `systemd/web-vpn-*` | README "Install" | `web-vpn.tunnel-exit` → ok tunnel searxng; `web-vpn.netns-shared`; `web-vpn.watch-timers` → active active | gluetun changing its control server or kill switch |
| Pinned images | compose | `docker compose up -d` | `web-vpn.image-pin` (gluetun, searxng, yacy) | |
