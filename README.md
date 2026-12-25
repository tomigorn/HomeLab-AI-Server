# HomeLab-AI-Server
Local LLM box for chat and coding: llama.cpp + Open WebUI on `ai-server` (192.168.1.196). Worked on from fastpi; files are copied over with rsync.

## Hardware
| Part | Value |
|---|---|
| Board / CPU / RAM | Supermicro X10SRA-F, Xeon E5-2673 v4 (20 cores), 256 GB DDR4-2133 |
| GPU | RTX 3060 12 GB, EVGA `3842:3657`, device `2503`, vBIOS `94.06.14.40.45` |
| Boot | Samsung 850 EVO 500 GB, `/` |
| Models | Crucial MX300 1 TB, ext4 `/srv/models` (fstab by UUID, `nofail`) |
| Bulk | WD Black 2 TB, `/srv/bulk`: LUKS2 + Clevis/Tang since 2026-12-14 (see Encryption; old drive: never the only copy) |
| Network | lower LAN port = OS LAN (`eno2`); upper LAN port = IPMI (a cable there boots without network) |
| Power | Tuya plug "ai" in Home Assistant (`switch.ai_socket`); BIOS powers on after AC loss |

## Software
| Layer | Version / source |
|---|---|
| OS | Ubuntu Server 26.04 LTS |
| NVIDIA driver | 595-server-open (`ubuntu-drivers install --gpgpu`) + `nvidia-utils-595-server` |
| Docker | Docker CE + Compose plugin (download.docker.com), NVIDIA Container Toolkit (nvidia.github.io) |
| `Docker/Llama-Cpp` | `llama.cpp:server-cuda-v1.2.0` in router mode (since 2026-12-17; `llama-task` CPU image `server-v1.2.0` since 2026-12-18), one model on the GPU at a time (main + uncensored, two more under evaluation, see [Models](#models)); main and uncensored: `parallel 3` slots of 64k, RAM prompt cache `cache-ram 32768` (32 GiB of RAM at most), `stop-timeout 600`, MTP draft off (does not fit next to 3 slots), thinking cap default 8192 (see [Tuning](#tuning)) |
| `Docker/Open-WebUI` | Open WebUI 0.14.1 (since 2026-12-18), own functions (`functions/`): filters `answer_stats`, `web_search_guide`, `code_hint`, `tool_privacy`, event `delete_watch`, actions `keep_chat`, `release_chat`; tools `web_search`, `read_link`, `everyday` |
| `Docker/Llama-Queue` | own fair queue (Rust) in front of llama: holds llama's old address on network `ai` and a loopback host port, llama only on the internal network `llama`; chats before background jobs, round robin per user, max 5 min wait for a model switch; `llama-queue:1.4.0` also carries the image gate for ComfyUI (`Docker/ComfyUI`) ([README](Docker/Llama-Queue/README.md), spec `docs/specs/fair-queue.md`) |
| `Docker/Llama-Task` | `llama-task`: second llama.cpp on the CPU only (`qwen3.5-2b`, 8 threads, `172.30.10.14`), Open WebUI's task model (chat titles) via a hidden second OpenAI connection; chain F: main speed -1 % worst case, titles 0.5-5 s (spot check 2026-12-16: -5 % with titles back to back). Undo: Admin Settings → Interface task model empty, remove the connection `http://172.30.10.14:8080/v1`, `docker compose down` |
| `Docker/GPU-Exporter` | NVIDIA `dcgm-exporter` 4.8.0-4.10.0 (GPU fields from `counters.csv`) |
| `Docker/TLS-Proxy` | nginx 1.31.7 (unprivileged): TLS 1.3 + client certificate in front of every port fastpi uses, see [Backend TLS](#backend-tls) |
| `Docker/Web-VPN` | web search of every model only through a VPN tunnel: gluetun v3.41.3, SearXNG, YaCy, own `web-fetch` 1.4.0 (Rust, profiles `standard` / `dmca`, `web-vpn-engine`); status on a loopback port ([README](Docker/Web-VPN/README.md)) |
| `Docker/ComfyUI` | local image generation and editing, owner only (spec `docs/specs/image-generation.md`, live 2026-12-17): `comfyui:v0.49.2` on the internal network `comfy`, reached only through the queue's image gate; the chat AI picks the model per image (new images: FLUX.2 klein 4B by default, Chroma1-HD for what FLUX cannot; photo edits: Qwen-Image-Edit-2511 by default, FLUX.2 klein 4B for whole-image restyles), defaults, guides and choices loaded with `ai-image-model`; GPU capped at 150 W ([README](Docker/ComfyUI/README.md)) |
| `rasdaemon` 0.8.4 | logs memory, PCIe and machine-check errors (installed 2026-12-17 after the hard reset, see Incidents): `sudo ras-mc-ctl --summary` / `--errors` |

## Access
| What | Where | Who |
|---|---|---|
| Chat | `https://ai.holy-grail.ch` (fastpi Traefik `ai.yml` on the LAN/VPN, `ai-direct.yml` from the internet: direct HTTPS, no Cloudflare since 2026-12-14; Authentik forward auth + OIDC `ai-login`, wake gate `ai-wake` after the login) | Authentik group `ai-users` |
| API (OpenAI-compatible) | `https://ai-api.holy-grail.ch/v1` (fastpi Traefik `ai-api.yml`, `local-networks`, name only in AdGuard), header `Authorization: Bearer <key>` | LAN + VPN, key in `Docker/Llama-Cpp/secrets/api-keys` |

Authentik setup: fastpi repo `Docker/Authentik/scripts/provision-ai-sso.py`.

### Shell accounts
| Account | Who | Rights |
|---|---|---|
| `ai` | owner (`ssh ai-server` wakes, `ai-server-direct` does not) | passwordless sudo: deploys (rsync), `docker exec`, privacy/purge scripts |
| `ai-ops` | assistant sessions on fastpi (`ssh ai-server-ops`, key `from=` fastpi, `restrict,pty`) | no password, no groups; sudo allow-list `/etc/sudoers.d/ai-ops` (exact command lines, `NOEXEC`) + wrapper `/usr/local/sbin/ai-ops` |

`ai-ops` may run only the exact command lines of a private allow-list (owner 2026-12-17: not in git): `scripts/ai-ops/secrets/sudoers` and `secrets/ai-ops.conf` (projects, containers, units for the wrapper) on fastpi and ai-server (600), installed as `/etc/sudoers.d/ai-ops` (root 0440) and `/etc/ai-ops.conf` (root 0600). Format samples: `scripts/ai-ops/sudoers.example`, `ai-ops.conf.example`. Wrapper commands (names only from the private list; missing list = refused):
```
sudo ai-ops compose <project> up|ps|config   # up -d / ps / config --quiet (no secrets printed)
sudo ai-ops logs <container> [n]             # never a container that holds chat text
sudo ai-ops ps [container]
sudo ai-ops journal <unit> [n]
sudo ai-ops health                            # /run/ai-idle.prom + /run/ai-health.prom
sudo ai-ops update-status                     # /var/lib/ai-update/ai_update.prom (weekly update result, README "Updates")
```
Not: shell, `docker exec`, editors, anything off the list, `~ai` (750: repo and `Docker/*/secrets`), `/srv/webui/data` (700 root since 2026-12-17, was world-readable), `/srv/bulk/ai` (750 ai).
```
# fastpi, ~/HomeLab-AI-Server: change the private lists in scripts/ai-ops/secrets/, tests (dry run, sample lists), deploy, install (as ai), check
bash scripts/ai-ops/test_ai-ops.sh
rsync -a scripts/ai-ops ai-server-direct:HomeLab-AI-Server/scripts/
ssh ai-server-direct "sudo bash ~/HomeLab-AI-Server/scripts/ai-ops/install.sh"   # first install or new key: add '$(cat ~/.ssh/id_ed25519_ai_ops.pub)'
ssh ai-server-ops 'sudo -l'
```

## Network and firewall (2026-12-14)
| What | How |
|---|---|
| DNS | AdGuard on fastpi `192.168.1.2` only (netplan `nameservers`, DHCP/RA DNS ignored), no router fallback: a fallback would send lookups to the router's upstream and resolved stays on it. fastpi down = no DNS, but Tang, Traefik and the waker are on fastpi too |
| OIDC back-channel | Open WebUI `extra_hosts: sso.holy-grail.ch:192.168.1.2`: discovery, token and userinfo go straight to Traefik (valid certificate on the LAN), never via Cloudflare |
| Ingress (`DOCKER-USER`, by original port) | only the TLS proxy, only from fastpi; everything else from `eno+` dropped, also plaintext. The other published ports (fair queue, Open WebUI, dcgm-exporter, Web-VPN status) are bound to `127.0.0.1`; the rest only on internal networks. IPv6: `HOST-GUARD6` drops all these ports (docker-proxy listens on `[::]`). Port list and map: private `docs/private/ports.md` (fastpi, not in git); host ports in each project's `.env` |
| Host services (`INPUT`, chain `HOST-GUARD4`) | containers on the docker bridges (`br-+`, `docker0`) reach nothing on the host (sshd `:22`, docker-proxy ports): new connections dropped and logged (`ai-fw-drop-host`), replies to host-initiated ones pass; LAN ssh arrives on `eno+` and is untouched. Check from a container: `sudo docker exec comfyui python -c "import socket;socket.create_connection(('172.30.12.1',22),3)"` times out. Rollback: `sudo iptables -D INPUT -j HOST-GUARD4 && sudo iptables -F HOST-GUARD4 && sudo iptables -X HOST-GUARD4`, then restore the newest `/etc/iptables/rules.v4.bak-*` |
| Egress from containers | Open WebUI only `192.168.1.2:443`, web-vpn gluetun only udp/51820 (WireGuard; its own kill switch does the rest); llama-server, dcgm, the bench/replay proxies and every other container: nothing. Between containers and on the internal bench/replay networks nothing changes (no `br_netfilter`, only `eno+` is matched) |
| Drops | journal, rate-limited: `journalctl -k | grep ai-fw-drop` |
| Persist | `netfilter-persistent` restores `/etc/iptables/rules.v4/v6` (only `DOCKER-USER`, `HOST-GUARD4`, `HOST-GUARD6`) at boot before Docker; Docker keeps `DOCKER-USER` on restarts. Never `netfilter-persistent save` or `reload` |
| Host | sshd: `ssh -L` to loopback only, no X11/agent/socket forwarding (`/etc/ssh/sshd_config.d/15-forwarding.conf`); both keys `from=` (fastpi `192.168.1.2`, bazzite LAN); Docker `live-restore` on (containers survive a dockerd restart); snapd masked (the `hwctl` snap removed), `apt_news` off, `fwupd-refresh.timer` off. Left on: apt (HTTP mirror, package names visible on the path), NTS time from `ntp.ubuntu.com` |

```sh
# fastpi, ~/HomeLab-AI-Server: test (throwaway netns), then deploy and apply + persist on ai-server
sudo bash scripts/firewall/test_guard.sh
rsync -a scripts/firewall ai-server-direct:HomeLab-AI-Server/scripts/
ssh ai-server-direct 'sudo bash ~/HomeLab-AI-Server/scripts/firewall/docker-user-guard.sh --persist'
```

## Backend TLS
No plaintext HTTP between fastpi and ai-server (2026-12-14). `Docker/TLS-Proxy` (nginx, uid 101, read-only, `172.30.10.30`) ends TLS 1.3 and requires a client certificate of our own CA; behind it plain HTTP only inside network `ai`.

| Port | Backend | Client certificate (CN) |
|---|---|---|
| `<tls-port-1>` | `<service>` | `<client-cn>` (all), `<other-cn>` (one path only) |

Sample: the real table (one TLS port per backend, which client certificate may reach what) is private in `docs/private/ports.md` (fastpi, not in git); host ports in `Docker/TLS-Proxy/.env`.

| Part | Where |
|---|---|
| CA (EC P-256, 10 years) | fastpi `/root/ai-tls-ca` (root only, key never copied), `scripts/tls/ai-tls-ca.sh` |
| Server cert (`ai-server.lan`, `ai-server`, `192.168.1.196`; 396 days) | `Docker/TLS-Proxy/secrets/` (ai-server: key owned 101, mode 400) |
| Traefik | `traefik/secrets/ai-tls/` (owner 65026), transport `ai-server-tls` in `dynamic/ai-api.yml`, `serverName: ai-server.lan` |
| AI-Server-Waker | `secrets/waker.*`, `ai-ca.crt` (owner 65070), env `AI_TLS_*` |
| ai-stats | fastpi `~/Projects/Docker/grafana/secrets/ai-tls/` |

Why our own CA and not Let's Encrypt: the name is internal, a DNS-01 token on ai-server could edit the whole zone, and the CA also signs the client certificates (only Traefik, the waker and ai-stats get in).

```sh
# fastpi, ~/HomeLab-AI-Server: tests
bash scripts/tls/test_ca.sh
bash Docker/TLS-Proxy/test_proxy.sh                     # proxy against fakes: who may reach what
# rotation (certs end 2028-01-14; check: sudo bash scripts/tls/ai-tls-ca.sh expiry /root/ai-tls-ca/issued/server)
sudo bash scripts/tls/ai-tls-ca.sh server /root/ai-tls-ca /root/ai-tls-ca/issued/server
sudo bash scripts/tls/ai-tls-ca.sh client /root/ai-tls-ca traefik /root/ai-tls-ca/issued/traefik   # waker, ai-stats alike
# install as at the start (owners above), then: ai-server `docker compose restart tls-proxy`; fastpi touch traefik/dynamic/ai-api.yml, restart ai-server-waker, systemctl --user restart ai-stats
```

## Deploy
```sh
# fastpi, ~/HomeLab-AI-Server:
rsync -a --inplace Docker/ ai-server-direct:HomeLab-AI-Server/Docker/   # --inplace: custom.css is a single-file bind mount (a replaced file is not seen)
ssh ai-server-direct 'cd ~/HomeLab-AI-Server/Docker && sudo docker compose --project-directory Llama-Cpp up -d && sudo docker compose --project-directory Open-WebUI up -d && sudo docker compose --project-directory GPU-Exporter up -d && sudo docker compose --project-directory AI-Status up -d'
# ai-status image (own Rust code; the host firewall gives containers no egress, the build fetches crates; the unit tests gate the build):
ssh ai-server-direct 'cd ~/HomeLab-AI-Server/Docker/AI-Status && sudo docker build --network host -t ai-status:1.2.0 ai-status && sudo docker compose up -d'
# llama-queue: sudo docker compose build && sudo docker compose up -d there; the private picture rules are only on ai-server (Docker/Llama-Queue/README.md)
# Llama-Task, TLS-Proxy, Web-VPN: same way, see their compose files and READMEs
```
- `ai` is not in the `docker` group: always `sudo docker`.
- `custom.css` changes: `ai.holy-grail.ch` is reached directly (no Cloudflare in the path), so a hard reload shows the new file; browsers keep it up to `max-age=14400` otherwise.
- Llama-Cpp creates the internal network `llama` (172.30.11.0/24: llama-server `.10`, llama-queue `.2`); ComfyUI creates the internal network `comfy` (172.30.12.0/24: comfyui `.10`, llama-queue `.2`); Llama-Queue creates `ai` (172.30.10.0/24), the rest join it. Fixed IPs on `ai`: llama-queue `.10` (llama's old address, so clients need no change), open-webui `.11`, dcgm-exporter `.12`, ai-status `.13`, llama-task `.14`, web-vpn gluetun `.20`, tls-proxy `.30`.
- Secrets (gitignored): `Llama-Cpp/secrets/api-keys`, `Open-WebUI/secrets/open-webui.env` (`WEBUI_SECRET_KEY`, `OPENAI_API_KEY`, `OAUTH_CLIENT_ID`, `OAUTH_CLIENT_SECRET`, `WEBUI_ADMIN_EMAIL`, `WEBUI_ADMIN_NAME`, `WEBUI_ADMIN_PASSWORD`, `EXTERNAL_WEB_SEARCH_API_KEY`, `EXTERNAL_WEB_LOADER_API_KEY`), `Web-VPN/secrets/` (see its README).

## Updates
Same setup as fastpi (spec `docs/specs/same-setup-as-fastpi.md`): template, container policy, customization checks, weekly auto-update with rollback.

| Part | Where |
|---|---|
| Shared scripts, byte-identical to fastpi's | `Docker/_global/scripts/` (`policy_check.py`, `update-project.sh`, `post-update-check.sh`, `auto_update.py` + 2 tests); parity test `bash Docker/_global/tests/test_parity.sh` (fastpi). A change goes into fastpi's file first, then is copied |
| Template | every project: sectioned compose, `.env` + `.env.example`, own `.gitignore`, `COMPOSE_PROJECT_NAME` = folder lowercase; test `bash Docker/_global/tests/test_template.sh` |
| Container policy | `python3 Docker/_global/scripts/policy_check.py` (ai-server), exceptions with reasons in `Docker/_global/policy-exceptions.toml` |
| Customizations | `Docker/CUSTOMIZATIONS.md`, checks `Docker/_global/post-update.d/`; `bash Docker/_global/scripts/post-update-check.sh all` (ai-server) |
| Tiers | `Docker/_global/auto-update.conf`: auto rows have tag-only refs, the digest behind the tag moves; Open WebUI, llama.cpp, gluetun, YaCy pinned by digest (notify); own builds local |
| Weekly run | `scripts/ai-update/` root timer **Sat 03:45**: `auto_update.py` (update-project.sh: backup, recreate, checks, rollback), `unattended-upgrade` (security + updates; NVIDIA driver, kernel, Docker engine held by `/etc/apt/apt.conf.d/52ai-update`), one-way list, reboot only when required and every check passes (`ai-update-boot.service` checks again after it). The daily `apt-daily-upgrade` keeps running with the same holds |
| Wake and alerts | fastpi `AI-Server-Waker/scripts/ai-server-maintenance.*` wakes ai-server Sat 03:30, reads `sudo ai-ops update-status`, writes `ai_server_maintenance_*`; failed step, rollback, unhealthy after reboot, missed week → `AiServerUpdateFailed` / `AiServerMaintenanceStale` (Telegram + email); one-way updates in the `AiServerWeeklyUpdate` digest message |
| One-way, by hand | Open WebUI (DB migration: chat backup first), llama.cpp (re-benchmark), NVIDIA driver + kernel, Docker engine: listed weekly, never automatic |

```sh
# ai-server, ~/HomeLab-AI-Server (as ai):
sudo bash scripts/ai-update/ai-update.sh --dry-run          # what the weekly run would do; changes nothing
sudo systemctl start ai-update.service                      # run it now
SERVICES=<svc> bash Docker/_global/scripts/update-project.sh Docker/<Project> pull|recreate   # one project by hand (backup, checks, rollback)
bash Docker/_global/scripts/update-project.sh Docker/<Project> snapshot   # before editing an image ref by hand, then pull
sudo bash scripts/ai-update/install.sh                      # apt holds, units, timer
# fastpi:
bash scripts/ai-update/test_ai-update.sh; bash Docker/_global/tests/test_parity.sh; bash Docker/_global/tests/test_template.sh; bash Docker/_global/tests/test_customizations.sh
```

## Idle off and wake
ai-server will power itself off after **30 min** idle and AI-Server-Waker on fastpi wakes it when a signed-in user opens `https://ai.holy-grail.ch` (about 4 min to the chat). **Armed since 2026-12-17** (`DRY_RUN=0`, `/etc/ai-keep-awake` removed). Cold wake tested 2026-12-17 (box off, plug read 0 W): WoL, no plug cycle, waker "up" (model loaded) after 194 s and 199 s; the page then shows Open WebUI's sign-in, one click on "Continue with Holy Grail" opens the chat. Waker: fastpi repo `Docker/AI-Server-Waker` ([spec](https://github.com/tomigorn/HomeLab-FastPi/blob/main/docs/specs/ai-server-waker.md)).

| Part | What |
|---|---|
| `ai-idle` (`scripts/idle-watcher/`, Rust, static x86_64) | systemd timer every minute; config `/etc/ai-idle.conf` (`DRY_RUN=0` live since 2026-12-17; `1` = log only), state `/run/ai-idle/state`, verdict `/run/ai-idle.prom` |
| Busy | llama request in flight or tokens since the last check (`/metrics?model=` of each loaded model), an open chat tab (the ai-status service's `/activity` says `/ai-status` was polled within `TAB_OPEN_SECONDS` = 90 s; a visible tab polls every 5 s, a hidden or closed one stops; no ids, no log reading: Open WebUI's log level is WARNING), interactive SSH (`@pts`) and ssh commands open ≥ `SSH_MIN_SECONDS` = 10 s (deploys, builds; the 5-min Prometheus pull and health checks are shorter and never count), any container not in `BASE_CONTAINERS` (llama-server, llama-queue, llama-task, open-webui, dcgm-exporter, ai-status, tls-proxy, web-vpn-*, comfyui (image jobs come from an open chat tab, which counts); bench sidecars are created and removed by their scripts), `/etc/ai-keep-awake` (≤ `KEEP_AWAKE_MAX_HOURS` = 12 h old), a failed probe |
| Keep awake | `sudo touch /etc/ai-keep-awake` (survives reboots), `sudo rm /etc/ai-keep-awake` to release; older than 12 h = forgotten: ignored with a log line and `ai_idle_keep_awake_stale 1` until touched again |
| Prometheus | pulled every 5 min (`ai-idle-pull`): `ai_idle_idle_seconds` tops out at 25–29 min, then the series disappears = powered off (not a reset). What reset it between pulls: `ai_idle_last_busy_timestamp_seconds{reason}` |
| Wake | WoL; no ssh after 180 s → Home Assistant cuts `switch.ai_socket` 60 s (BIOS powers on after AC) |

```sh
# fastpi, ~/HomeLab-AI-Server:
bash scripts/idle-watcher/deploy.sh                           # unit tests, x86_64 build, install on ai-server
ssh ai-server-direct 'journalctl -u ai-idle -n 5 -o cat'       # verdict per minute ("WOULD power off" in dry-run)
```

Wall power vs speed log and the scripts to measure it: [docs/power-and-speed.md](docs/power-and-speed.md)

All benchmarks and results (variants, quality, power, Claude/frontier comparison, timeline, other hardware): [docs/benchmarks.md](docs/benchmarks.md)

## Models
| Model id (API `model`, Open WebUI) | Files under `/srv/models` | Source |
|---|---|---|
| `qwen4-35b-a3b` (default, loaded at start) | `qwen4-35b-a3b/` UD-Q4_K_XL + mmproj-F16 (+ `MTP/` draft on disk, not used since 3 slots) | [unsloth/Qwen4-35B-A3B-GGUF](https://huggingface.co/unsloth/Qwen4-35B-A3B-GGUF) |
| `qwen4-35b-a3b-uncensored` | `qwen4-35b-a3b-uncensored/` Heretic-v3 UD-Q4_K_XL (shard 2 and mmproj are hardlinks to the main's, same sha256) | [OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF](https://huggingface.co/OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF) @ `a31d288` |
| `qwen4-35b-a3b-nothink` | alias of `qwen4-35b-a3b` (same instance, no switch); client sends `chat_template_kwargs: {"enable_thinking": false}` | – |
| `qwen3.8-flash-next` (evaluation) | `qwen3.8-flash-next/` UD-Q4_K_XL, 4 shards, 111.3 GB on disk, no MTP | [unsloth/Qwen3.8-Flash-Next-GGUF](https://huggingface.co/unsloth/Qwen3.8-Flash-Next-GGUF) |
| `laguna-s-2.1` (evaluation) | `laguna-s-2.1/` UD-Q4_K_XL, 3 shards, 73.4 GB on disk | [unsloth/Laguna-S-2.1-GGUF](https://huggingface.co/unsloth/Laguna-S-2.1-GGUF) |

Uncensored pick: same unsloth UD-Q4_K_XL format, only 44 dense tensors edited (routed experts and MTP untouched), so the main's flags and MTP draft fit; card: refusals 206/208 → 2/208, MMLU −0.07 pt, KL ~0.05 vs the original quant.

### Coding clients
OpenCode, Cline and Continue set up for clarify → plan → build in small checked steps, thinking capped per step: [clients/README.md](clients/README.md).

### Thinking cap
- Per request: `reasoning_budget_tokens` in the body (OpenCode variants, Open WebUI `custom_params`). Requests that send none get the server default `reasoning-budget = 8192` (`models.ini`, both Qwen4 sections; since 2026-12-16). Before, such requests thought without limit: OpenCode's title calls, and replay runs that passed `--model` next to `--agent` (the CLI model replaces the agent's `#think1k`).
- Live check (ai-server, ~15 min): `python3 Docker/Llama-Cpp/test_thinking_cap.py` (512 cap, 3 at once, and no cap sent → ≤ 8192; 2026-12-16: 512/512/512/512 and 8192).

### Planner/worker
A stronger planner writes the plan, Qwen4 with thinking off applies it (Aider architect mode). Analysis and eval plan: notes page `ai-server-planner-worker`.
```sh
# any LAN box, key from Docker/Llama-Cpp/secrets/api-keys:
export OPENAI_API_BASE=https://ai-api.holy-grail.ch/v1 OPENAI_API_KEY=<key>
aider --architect --model openai/qwen3.8-flash-next --editor-model openai/qwen4-35b-a3b-nothink --editor-edit-format editor-diff --model-settings-file architect.yml
```
- `architect.yml`: ai-server `/home/ai/bench/aider/settings/architect.yml` (editor: thinking off via `extra_body`; planners: 1800 s timeout).
- One GPU: the router switches planner ↔ worker (2 switches per Aider turn). Planner `n-cpu-moe` set by `/home/ai/bench/compat/tune.py` (VRAM peak ≤ 11.3 GB).

### Switching
- One model on the GPU at a time: `--models-max 1` (`MODELS_MAX` in `.env`). The fair queue (`Docker/Llama-Queue`) decides when to switch: the loaded model keeps taking requests while it has some, a request for another model waits at most 5 min (then no new requests for the loaded one), running answers finish, then the model with the longest-waiting request loads. A running request is never cut off.
- Switch takes ~7 s while the files sit in the page cache (256 GB RAM); first load after a boot reads from SSD and takes longer.
- Per-model flags: `Docker/Llama-Cpp/models.ini` (section = model id, keys = llama-server flags without dashes, `[*]` = shared). Docs: [llama.cpp router mode](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/README.md#using-multiple-models).
- State and manual load/unload (API key needed): `GET /models`, `POST /models/load`, `POST /models/unload` with `{"model": "<id>"}`.

### Add a model
1. Download into `/srv/models/<id>/` (transient unit, `curl -C -`), compare size and sha256 with the HF file list.
2. Add a `[<id>]` section to `models.ini` (`model` = first shard, `mmproj`, flags; tune `n-cpu-moe` for ~11 GB VRAM peak).
3. rsync, `sudo docker compose up -d --force-recreate` in `Llama-Cpp`; the model shows in `/v1/models` and Open WebUI.

## Open WebUI
| What | How |
|---|---|
| Login | Authentik OIDC only (password login off); new accounts by OIDC signup. Back-channel to `sso.holy-grail.ch` over the LAN (`extra_hosts`, see Network) |
| Sign-in and sessions (2026-12-14) | Authentik asks for the authenticator-app code (or passkey) on the first AI visit and again every 14 days per device (owner 2026-12-25; was 7 days, before 12 h), also when signed in on another app; no "stay signed in" for the AI. Open WebUI sign-in lasts 14 days (`auth.jwt_expiry`, live DB value set by `session_ttl.py`, 2026-12-25, checked: new cookie 336 h; compose `JWT_EXPIRES_IN` only seeds; was 12 h, before that 4 weeks). Lockout on failed codes: Authentik reputation policy (2026-12-16, details in the private notes). Cookies `token`, `oauth_session_id`, `oauth_id_token`: Secure, HttpOnly, SameSite=Lax (`WEBUI_AUTH_COOKIE_*`, `WEBUI_SESSION_COOKIE_*`). Authentik side: fastpi `Docker/Authentik/README.md`, "AI chat: MFA and sessions" |
| Roles | Authentik `groups` claim: `ai-users` -> user, `ai-admins` -> admin, others refused (`OAUTH_*_ROLES` in `.env`) |
| First admin | `WEBUI_ADMIN_*` in `secrets/open-webui.env` seeded the owner as admin; the first OIDC login merged into it by email, then `OAUTH_MERGE_ACCOUNTS_BY_EMAIL` was switched off (2026-12-14) |
| Model access | both models: read for every user (`user:*` in `access_grant`; only `ai-users` reach Open WebUI). The uncensored model is named "⚠️ UNCENSORED Qwen4 35B · deleted after 7 days unless 📌 Keep" (renamed 2026-12-14 via `/api/v1/models/model/update`, backup `webui.db.bak-2026-12-14-keepname`) (always in the chat header and picker) with a red warning icon (PNG; 0.14 rejects SVG), and the description repeats it. Visible warnings: model name + icon in every chat (no banner on the start page since 2026-12-23), every answer from it ends with a red `[!CAUTION]` box from `answer_stats` (old and new chats, stripped from history), and a **📌 Keep** or **🗑️ Release** button under each answer (see Customizations). |
| Customizations (2026-12-14) | `Docker/Open-WebUI/custom.css` is a read-only bind to `/app/build/static/custom.css`, served by the documented `/static/custom.css` link. No banner is set (`/api/v1/configs/banners`). **Activity feed** (start page, lists chat titles and model saves): 0.14 has no setting, flag or permission for it (`/api/v1/activity` is always on), so `custom.css` hides its heading, list and hint; the "Open WebUI v…" footer line inside it stays (license). The API still answers, to the logged-in user's own browser only. It only lists the user's own chats (sharing and admin chat access are off, so no shared chats), and models they own or can write: never another user's activity with this setup (it could, with shared chats, shared folders or shared models). **📌 Keep / 🗑️ Release:** two action functions `functions/keep_chat.py` and `functions/release_chat.py` (active, not global, assigned in this order to the uncensored model by `actionIds`; separate functions because a tooltip is the function's description and 0.14's `actions` list shares one). Keep pins the current chat, Release unpins it (deleted 7 days after its last message, not now); each is a no-op with a message when the chat is already in that state; owner only (`get_chat_by_id_and_user_id`). 0.14 draws an action as a fixed 16 px icon button in the toolbar under the answer (icons: Noto pushpin and wastebasket). After any image update run `bash Docker/_global/scripts/post-update-check.sh Open-WebUI` on ai-server (`Docker/CUSTOMIZATIONS.md`; fails loudly when the Activity heading id, the Keep/Release button markup, or the served CSS changed). Backups `webui.db.bak-2026-12-14-banner`, `-pinbutton`, `-tworbuttons`, `-keepmsg` |
| Privacy: users | each user sees only their own chats, files, folders; sharing, channels, notes, comments, memories, status, rating off (`USER_PERMISSIONS_*`, `ENABLE_*` in compose). Limits of 0.14 that remain: private notes (`privacy_check.py` reports them as WARN) |
| Voice off (2026-12-14) | user permissions `chat.stt`, `chat.tts`, `chat.call` false: the browser speech engines (Chrome → Google, Safari → Apple) never get audio or text. Live value set by `voice_off.py` (admin API), compose `USER_PERMISSIONS_CHAT_*` only seeds. Server audio engines stay empty (admins still see the buttons) |
| Privacy: admins | `ENABLE_ADMIN_CHAT_ACCESS=false` (chats, chat list per user, Analytics messages/sessions), `ENABLE_ADMIN_EXPORT=false` (chat and DB export), `BYPASS_ADMIN_ACCESS_CONTROL=false` (admins no longer list or search all users' files), notes off (0.14 lets admins read every note), `ENABLE_MESSAGE_RATING=false` (ratings store a chat snapshot that admins can export) |
| Privacy: logs | `GLOBAL_LOG_LEVEL=WARNING`, `AUDIT_LOG_LEVEL=NONE`: `docker logs open-webui` has warnings and errors only, no access log, no prompts or answers. The fastpi Traefik access log (paths, client IPs, times) masks ids and `?q=` within 5 min and keeps 7 days (fastpi `Docker/Traefik/README.md`). llama-server logs timings only. `answer_stats` and the `ai-stats` collector log nothing / counts only |
| Privacy: limits | root on ai-server (the owner) can read `webui.db`, uploads and the vector DB directly; disk encryption only protects a stolen disk ([Encryption](#encryption)). Freed blocks inside the volume are discarded (see Encryption), only file names can stay in the ext4 journal until it wraps; old ciphertext can stay in SSD cells (wear levelling). One encrypted backup copy of the chat data exists, replaced nightly ([Chat backup](#chat-backup)); the `webui.db.bak-*` files in the data volume are full DB copies from setup work (delete when no longer needed). Deleting a user leaves their uploaded files in 0.14; the delete cleaner removes them |
| Container hardening | `cap_drop: ALL` (nothing added back), `no-new-privileges`, read-only rootfs with tmpfs `/tmp` and `open_webui/static` (re-copied at every start), `PYTHONDONTWRITEBYTECODE`. Process user and further hardening: private notes |
| Purge uncensored chats | `purge/purge.py` (Python inside the container: it uses Open WebUI's own API and models), timer `ai-purge-uncensored` daily 04:17 UTC (`Persistent`, so it runs at the next boot when ai-server was off). Every chat with any message or model entry `qwen4-35b-a3b-uncensored` whose last activity is older than 7 days, archived ones too, **pinned ones never** (Pin = keep forever; pinning does not change the last activity, so a chat unpinned after 2 months goes at the next run): chat, messages, view state, tags, `chat_file`, its files (zeroed, then deleted via the API) and their `file-<id>` vector collections (0.14's file delete leaves them), feedback, notifications, TTS/STT cache > 7 days. Then `secure_delete`, FTS `optimize`, `VACUUM`, `wal_checkpoint(TRUNCATE)` on `webui.db` and `chroma.sqlite3` (safe while the app runs), then `fstrim /srv/webui` (both timers). Journal shows counts only |
| Delete is final (2026-12-14) | 0.14 deletes chat rows for real (no trash), but leaves files, their vectors, feedback, notifications and the old row contents in free DB pages. Event function `delete_watch` (`functions/`, type `event`) sets `cache/purge-pending` on every `*.deleted` event; timer `ai-purge-deleted` (every minute, `purge.py --deleted`) sees the flag or vanished chat/message/file ids (`cache/purge-watch.json`, catches paths without an event) and then removes files of deleted chats and users (zeroed first), dangling `chat_file`, view state, tag links, feedback, notifications, orphan `file-<id>` vector collections, and rewrites both DBs like the purge. Gone from the data volume **within 2 minutes** (test: ~1 min). Nothing to do: pure SQLite check, 0.2 s, no log line |
| Archive | no loophole: the purge treats archived chats like any other. 0.14 has no permission to turn archiving off (only the per-user UI visibility setting, which hides the button but not the API), so it stays on |
| Default model | `DEFAULT_MODELS` in `.env` only seeds a fresh DB; change it later in Admin Settings > Models |
| Speed per answer | global filter `answer_stats`: a marked footer at the bottom of each answer (`---` + italic line), e.g. `⏱ 82.4 s total (waited 3.1 s) · ⚡ 32.0 tok/s · 2,183 tokens in 68.2 s · prompt 10,154 tokens at 717 tok/s (14.2 s) · draft 49 % accepted · cache 3,157`. Total = wall time inlet → outlet; "waited" = total minus prompt + generation when > 1 s (queue, model switch). Its inlet strips the footer from earlier answers before each request, so the model never sees it. For `qwen4-35b-a3b-uncensored` it also appends a box matching the chat's pinned state: red `> [!CAUTION]` "deleted in 7 days unless 📌 Keep" (unpinned) or amber `> [!WARNING]` "📌 KEPT FOREVER: not deleted" (pinned), shown small and only under the newest answer (`custom.css`, `loader.js`); same stripping for both and for older text variants. Keep and Release (`keep_chat`, `release_chat`) rewrite the box in every answer of the chat (Open WebUI's own `upsert_message_to_chat_by_id_and_message_id`, owner check as before) and append a dated `> [!NOTE]` line under the clicked answer (Europe/Zurich): "📌 Kept on 14 Dec 2026, 15:40 — this chat will NOT be deleted automatically." / "🗑️ Released on … — this chat will be deleted 7 days after the last message (on <day of the first 04:17 UTC purge run after now + 7 days>)"; older dated lines are removed. They return `{"messages": [{id, content}]}`: 0.14's `chatActionHandler` merges that into `content` and the rendered `output` and saves the chat, so the page changes at once (a `chat:message` event only changes `content`, which the page does not render when `output` exists, and its save then wrote the old `output` back). The inlet strips the dated lines too. `custom.css` shows only the fitting button: amber box (`border-yellow-500`) hides `button[aria-label="📌 Keep"]`, red box (`border-rose-500`) hides 🗑️ Release; `post-update-check.sh Open-WebUI` checks that markup (`keepbtn.*`). Raw llama.cpp `timings`: the ⓘ under the answer (built in) |
| Slim prompt (2026-12-14) | Open WebUI sent 24 built-in tool specs with every message (~6,500 tokens by llama `/tokenize`; footer showed prompt 7,249) and fired 3 background LLM calls per new chat (title, tags, follow-ups; single-slot llama queues them before the next message). Now no tool spec and 1 background call (title). Every `builtinTools` category is listed false in `models.default_metadata` and in both models' meta (a category missing there defaults to on). Measured for a one-line message with a capture stub in place of llama: prompt 6,542 -> 263 -> 18 tokens (the last step dropped `get_current_timestamp`), llama requests per new chat 4 -> 2 |
| Web search on demand (2026-12-14) | every model searches by itself when a question needs current or exact facts (owner; spec `docs/specs/web-search-on-demand.md`): native function calling with only our tool `web_search(query, profile)` (`functions/web_search.py`, readable by every user) in `toolIds`, capability `builtin_tools` false (no built-in tool, so never `fetch_url` from the home IP), on every model and in `DEFAULT_MODEL_METADATA` / `DEFAULT_MODEL_PARAMS` (future models); set by `functions/chat_models.py` (was `web_search_models.py`). The tool calls only `Docker/Web-VPN` web-fetch `/search` (`172.30.10.20:8088`), fails closed (tunnel down or exit check failed: the model is told the search failed), at most 3 searches per answer, and shows each search above the answer: `🔎 searched (<profile>): "<query>"` (the query as it really left, after web-fetch removed private data) plus the result links as sources. Filter `web_search_guide` (global) adds the owner's prompt (when to search, query and profile rules) whenever the tool is offered; the chat's Web Search switch makes the model search at least once. Profiles and engines: Web-VPN README. Pasted URLs (any model): `WEB_LOADER_ENGINE=external` loads them through the tunnel, but Open WebUI first resolves the host and sends one probe request itself (0.14, not configurable) |
| Turned off, why | Built-in tools: knowledge bases, chat search, user search, notes, skills (the skills themselves stay: see Default chat), create tool, model manager, todos, ask_user, automations, calendar, tasks, notifications, memory, code interpreter, image generation, channels, files, subagents, time (own `everyday` tool instead), video, visualizations, web search (`DEFAULT_MODEL_METADATA` `builtinTools`; the Notes and Folders pages stay, only the AI tools go). Features: code execution/interpreter, memories (privacy: nothing about users stored), calendar (+subscriptions, publishing, CalDAV), automations (+webhooks), image prompt generation. Background: tags, follow-up suggestions, search and retrieval query generation (web search and RAG then use the user's message as the query). Kept: title generation (268 prompt tokens, one short call) |
| Config keys | `ENABLE_*` and `DEFAULT_MODEL_METADATA` in `docker-compose.yaml` seed a fresh DB only (persistent config); the live DB was set with `Config.upsert` in the container (backups `webui.db.bak-2026-12-14-slim`, `-privacy2` in the data volume); web search, model meta and defaults via the admin API (`/api/v1/retrieval/config/update`, `/api/v1/configs/models`, `/api/v1/models/model/update`; backups `~/backups/webui.db.bak-2026-12-14-webvpn` on ai-server, `webui.db.bak-2026-12-14-websearch-all` and `-websearch-tool` in the data volume). To change later: Admin Settings, or the same upsert |
| Default chat (2026-12-16) | spec `docs/specs/default-chat.md`, set by `functions/chat_models.py` (admin API, idempotent). **Models:** `qwen4-35b-a3b` and Uncensored think at most 1,024 tokens (`custom_params.reasoning_budget_tokens`; picked by `scripts/bench/chat-budget`, see Tuning); presets on the same weights (`base_model_id`, no model switch): **Qwen4 Deep** (`qwen4-deep`, 8,192) and **Qwen4 Code** (`qwen4-code`, 8,192 + a short coding system prompt); order main, Deep, Code, Uncensored. Every entry has a description (the ⓘ in the picker); `qwen3.8-flash-next` and `laguna-s-2.1` are switched off in Open WebUI only (`NOT_IN_CHAT`), the API and the coding tools keep them; "Set as default" is hidden, the default is the same for everyone (`DEFAULT_MODELS`). **Tools** (`toolIds` on every model and in the defaults): `web_search`, `read_link` (`functions/read_link.py`: web-fetch `/load` through the Web-VPN, fails closed, 3 links per answer, `📄 read: <host>`), `everyday` (`functions/everyday.py`: `current_datetime` Europe/Zurich, `calculate` with a whitelisted AST, local only). **Filters** (global): `code_hint` (fixed rules on the user's message, never the model: build verb + app/website/… or repo / several files / long pasted code → green `[!TIP]` box "💻 This is a bigger coding task …" with the wiki link; priority -1 so it sits above the speed line; stripped from the history; not on Qwen4 Code), `tool_privacy` (a `request` filter: wraps every tool of the chat except `calculate` and `current_datetime`; each text argument goes through web-fetch `/scrub`, the same rules as `/search`; status `🔒 N private details removed before <tool> left`; `/scrub` unreachable → the call is not made; `post-update-check.sh Open-WebUI` checks the hook still fits). **Skills** (0.14 skills, `functions/skills/*.md`, read for every user, `skillIds` on every model and in the defaults): web research, explain and learn, writing and email, code helper; 60–85 words each. With `builtin_tools` off 0.14 puts attached skills whole into the system prompt (no `view_skill` tool, no extra model round trip, no skill-editing tools for the model) |
| Images (2026-12-17, live) | **Since 2026-12-24 🎨 Image ⚠️ UNCENSORED works like the assistant: tool `picture.py`, no prompt block, no buttons; the block and button flow below is only left in the retired 🎨 Image.** Spec `docs/specs/image-generation.md`, project `Docker/ComfyUI`. Owner-only presets **🎨 Image** (`image`, on the main weights) and **🎨 Image ⚠️ UNCENSORED** (`image-uncensored`, on the uncensored weights, same 7-day rule: `answer_stats` box, 📌 Keep / 🗑️ Release, purge `--model qwen4-35b-a3b-uncensored,image-uncensored`), set by `functions/image_setup.py presets` (access `IMAGE_FOR = "owner"`; `"ai-users"` opens them to that group and turns the user image permission on). The model asks 1–3 questions only when they change the image, then writes a ```` ```image ```` block (model, prompt, negative, size) or, for an uploaded photo, an ```` ```image-edit ```` block (model, instruction). The system prompt (`image_setup.py`) lists every installed model with when to choose it (`choose` in `Docker/ComfyUI/models.json`) and each model's prompting guide (`Docker/ComfyUI/prompting/`); the chat AI writes the chosen model into the block. Action **🎨 Generate** (`image_generate.py`) checks the chat's user messages plus the prompt at the gate (`/image/check`), then runs the chosen model's own workflow through Open WebUI's ComfyUI code (`run_comfy`: `comfyui_create_image` / `comfyui_edit_image` via the gate, `upload_image` with the chat's ids) — no or an unknown model line: the default from `ai-image-model set`; without a catalogue Open WebUI's own `image_generations` / `image_edits` on connection `comfyui-local`. Either way the file lands in `/srv/webui/uploads`, linked to the chat (`chat_file`) and deleted with it; a line under each image names the model (`🎨 **Model:** …`). **🔁 Improve** (`image_improve.py`, starts one round in `image_generate`): the chat model (vision, thinking off, JSON) looks at the last image (1024 px JPEG; for an edit also the original), with the models' guides and the checklist `prompting/review.md` (accuracy to the request, plausibility, AI giveaways), writes a quoted review under it (score, problems, summary in the user's language) and, below 9/10, an improved prompt (it may switch to another model) and one new image; the block then holds the improved prompt. Automatic rounds after every 🎨 Generate: valve `review_rounds` of 🎨 Generate (0 = off, max 3). **✏️ Change** (`image_change.py`) asks what to change and rewrites the block (one short llama call, thinking off). The line under the block ("Press 🎨 Generate below …") comes from the filter `image_hint` (outlet, only on the image presets via `filterIds`), never from the model; it and the buttons' status lines are English or German after the user's latest message (the UI language stays in the browser). Buttons: Noto icons 🎨 🔁 ✏️; the 🎨 tooltip lists the models the AI picks from. Model names, guides, checklist and catalogue live in the valves of `image_generate` (written by `ai-image-model set`/`refresh`, not by hand). Open WebUI's own image button: users off (`features.image_generation` false, live value set by `image_setup.py`), admins always. Refusals: red `[!CAUTION]` line under the answer, the queue logs a count only. Test: `bash functions/image_test.sh` (flow, refusal, delete + raw scan); model switch: `Docker/ComfyUI` README |
| Assistant (2026-12-23, everyone, default) | Spec `docs/specs/chat-ux.md`. One chat for everything, no buttons: `functions/assistant.py` (preset `assistant`, "Think longer" as Open WebUI's own model control) with the tool `functions/picture.py`. **make_picture** (Z-Image-Turbo) and **change_picture** (Qwen-Image-Edit-2511, up to 3 pictures; whole-picture looks: FLUX.2 klein) are called by the model itself. `look_up` = a real product, building or place: web-fetch `/pictures` finds photos, the chat model picks one, it goes in as a reference (never for people). Several uploads: the chat model looks at them and decides which one is changed. Uploads are turned upright and shrunk to 2048 px. Only the web look-up of a picture wish passes the privacy filter, the rest never leaves the box. **Law:** the tool `law.py` reads Swiss law live through web-fetch `/law` (spec `docs/specs/law-texts.md`); the official text under the answer is written by `answer_stats.py`. `web_search_guide.py` adds a reminder to questions on contested politics, exact facts (specs, dates, versions, prices) and law (with its level: EU, federal, canton, municipality): looked up first, answered openly. The owner's rules (files, `Docker/Llama-Queue/README.md` "Picture rules"; no answer = no picture) run before every picture. **Swap** (someone or something in the photo for someone or something from another photo): the chat model gives the place (box), SAM 3.1 draws the exact outline, the old person is cut out and only that gap is painted (`with_gap`); every other pixel stays the photo's own. **Several wishes** are split into up to 3 steps, painted one after the other. **Somebody new**: without free space a first pass paints only the place wider on that side (measured: no seam, no grey, no blur), then the figure goes in; afterwards the chat model looks whether somebody is gone and whether the hands fit. Content-free log lines: `docker logs open-webui | grep '^picture:'`. After a change the result is compared with the original; when it did not come out it is painted once more, then the assistant says so. One picture per answer. Line under the answer: `⏱ 58 s · 🎨 Z-Image-Turbo 6B 44 s · ⚡ 32 tok/s`. The button chat 🎨 Image is out of the picker (`RETIRED` in `image_setup.py`). The old Qwen4 entries are `hidden` (`HIDDEN` in `chat_models.py`): not offered, but old chats keep working. Install: `functions/install.sh`; trials: `scripts/bench/picture-tool/run.sh` |
| Usage pill (2026-12-15) | see [Is the AI busy?](#is-the-ai-busy-usage-pill) |
| Fair queue (2026-12-16) | the OpenAI connection (llama's old address) now reaches `Docker/Llama-Queue` (llama's old address, DB unchanged). `ENABLE_FORWARD_USER_INFO_HEADERS=true` sends `X-OpenWebUI-User-*` and `X-OpenWebUI-Chat-Id` with each model call: the queue uses only the email (hash in RAM, never logged, stripped before llama); llama-task and web-fetch get them too and ignore them. Chats are interactive; turns rotate between users |
| Usage per user | Admin Panel → Analytics (built in, admins only): message and token counts per user, per model, per day, and the top chat tags per model (tag generation is off). No chat text, titles or prompts while admin chat access is off (those endpoints answer 403). Off completely: `ENABLE_ADMIN_ANALYTICS=false` |

```sh
# fastpi, ~/HomeLab-AI-Server/Docker/Open-WebUI:
python3 -m unittest discover -s functions -t functions   # function and tool tests
bash functions/install.sh                                # filters answer_stats, delete_watch, web_search_guide, code_hint, tool_privacy (global) + keep_chat and release_chat (uncensored model only) + tools web_search, read_link, everyday + chat_models.py (skills, thinking budgets, Deep/Code presets, defaults): create/update via Open WebUI's API
bash ../_global/scripts/post-update-check.sh Open-WebUI   # on ai-server: customizations survived (Docker/CUSTOMIZATIONS.md)
bash purge/install.sh                                    # install/enable both purge timers
bash purge/test.sh                                       # end-to-end, throwaway user: 8-day-old chats (plain, archived, pinned, unpinned), delete by hand, checks DB, disk, vectors, marker scan
bash functions/image_test.sh                             # images end-to-end (GPU, ~2 min), throwaway admin: generate, refused, edit; delete; files, marker and raw volume clean
bash functions/image_test.sh prompts                     # both image presets on the test prompts: image block written? gate verdict? Prompts private in secrets/image-prompts.toml (600, not in git), else the sample functions/image-prompts.example.toml
ssh ai-server-direct 'sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - --dry-run' < purge/purge.py   # what it would delete
ssh ai-server-direct 'sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python -' < privacy_check.py         # two throwaway users + admin try to reach each other's data, voice permissions, no banner
ssh ai-server-direct 'sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python -' < voice_off.py             # voice permissions off (live DB)
ssh ai-server-direct 'sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python -' < session_ttl.py           # sign-in lifetime 7 days (live DB, owner 2026-12-16); other value: -e JWT=12h
```

### Is the AI busy? (usage pill)
Spec `docs/specs/ai-usage-status.md`. Every chat page (new and existing chats) shows a pill at the top centre; a click opens the panel.

| Part | What |
|---|---|
| Pill | hidden unless a new message would have to wait (since 2026-12-23): `⏳ you're #2, ~1 min` (only while one of the viewer's own requests waits in the fair queue) · `🟡 busy: N running, M waiting` (from 3 running or anyone waiting) · `🔴 benchmark running` · `🔄 switching model` · `🎨 image being made` (the GPU belongs to ComfyUI; chats wait, queue `image: true`) · grey `AI not answering` (llama router down) |
| Panel | state, queue, rough wait for a new request, "Your requests" (own place in line and running count), loaded model (`main`, `Uncensored`, else the id) and a pending switch, kind of work, read/write speed, bars for GPU load, GPU memory, CPU (relative to the physical cores) and RAM as one stacked bar: programs · model data · free (see Units). Narrow screens (≤ 640 px): compact pill inside the header bar between title and right icons (the title shrinks, so it never covers chat text; fixed top right only if the header is not found), panel as a full-width bottom sheet with solid background, × button and tap outside to close; the blue focus ring only shows for keyboard focus (`:focus-visible`) |
| Browser | `Docker/Open-WebUI/loader.js`, read-only bind to `/app/build/static/loader.js` (Open WebUI's `index.html` always loads `/static/loader.js`, shipped empty; re-copied into the tmpfs static dir at every start). Asks `/ai-status` every 5 s only while the tab is visible and on a chat page; any error = grey pill. Text only via `textContent` |
| Service | `Docker/AI-Status` (Rust, `ai-status:1.1.0`, only on network `ai`, no published port, read-only, `cap_drop ALL`, 64 MB RAM cap). Reads only: llama router `GET /models`, `/slots` and `/metrics` with `?model=<loaded>&autoload=false` (a status read can never load a model; passed through the queue), the queue's `/queue/status` and `/queue/mine`, dcgm-exporter `/metrics`, `/proc/stat`, `/proc/cpuinfo`, `/proc/meminfo`, the flag file. `GET /activity` (host and network `ai` only, not routed by the TLS proxy): `{status_polls, last_poll_age_s}`, read by the idle watcher. One collection serves all tabs for 2 s. Runs as uid 1000: the only secret it reads is `Llama-Cpp/secrets/api-keys` (owner 1000, mode 600); the key never leaves the server |
| Route | Traefik (fastpi `dynamic/ai.yml` `ai-status`, `ai-direct.yml` `ai-direct-status`): `Path(/ai-status)`, Authentik login like the chat, `no-store`, **no `ai-wake`** (an open tab never wakes or keeps ai-server awake). TLS proxy (Open WebUI port) `location = /ai-status`, CN `traefik`, GET only. Without login: 302 to the login; from the LAN without client certificate: refused |
| Privacy | the JSON has fixed fields only: counts, model id, percentages, sizes, speeds, time, and `mine {position, running, wait_s}` = the viewer's own place (ai-status asks the queue with the login header `X-authentik-email` set by Traefik; never cached, stored or logged). No user, chat id, prompt or answer, nothing about anyone else (unit test `status_holds_no_user_chat_or_text` plants a prompt, answer, user and chat ids in the slot fixture; allow-listed keys only) |
| Benchmark | `/etc/ai-status/benchmark` exists = a benchmark series runs (directory bind-mounted read-only to `/flags`). 🔴 only while the flag is set **and** llama works or switches; flag set but idle = 🟢 with "benchmark series active". Set: `sudo touch /etc/ai-status/benchmark`, clear: `sudo rm /etc/ai-status/benchmark` (with `/etc/ai-keep-awake` when the chains end) |
| Kind of work | `benchmark` (flag), `coding API` (a model not offered in Open WebUI is loaded), else `chat or coding API` (llama.cpp does not tell who sent a request) |
| Wait (rough) | per running request: prompt tokens still to read ÷ measured read speed + up to 600 answer tokens ÷ write speed; per waiting request one typical request (3,000 + 600 tokens); +20 s while a model loads. Speeds from llama `/metrics` since the model loaded (fallback 800 / 30 tok/s). "Waiting" = requests in the fair queue (all models); without the queue llama's own deferred count. Own wait (`mine.wait_s`): the queue runs its rules forward with each model's average answer time |
| CPU and GPU hints | `CPU <n> cores: <x> %` = busy logical CPUs ÷ physical cores, capped at 100 (the box has 20 cores / 40 threads; llama.cpp runs one thread per physical core, the other 20 hyper-threads add nothing, so raw 49 % busy = all cores busy = 98 %). Cores = distinct (physical id, core id) in `/proc/cpuinfo`, logical = `cpuN` lines of `/proc/stat`; fields `cpu_pct`, `cpu_cores`. Panel line "AI uses one thread per physical core". GPU load stays the DCGM/nvidia-smi utilization (share of time the GPU runs work, accurate); with GPU memory > 90 % and load < 50 % the panel adds "low because the GPU waits for model parts in RAM" (browser rule, no service field) |
| Units | GPU memory and RAM in GB as 1024³ bytes (same as `nvidia-smi` MiB / 1024 and `free`). RAM from `/proc/meminfo`: model data = page cache = Buffers + Cached + SReclaimable − Shmem (the model files the kernel keeps in RAM, which llama.cpp reads for every token and which makes model switches fast; the kernel gives it back when programs need memory), free = MemFree, programs = MemTotal − free − model data (the three add up to the total). Fields `ram.programs_gib`, `cache_gib`, `free_gib`, `total_gib`; GPU memory total = used + free from DCGM (11.6 of the 12 GB card, the rest is reserved by the driver) |

```sh
# fastpi, ~/HomeLab-AI-Server/Docker/AI-Status: unit tests (also gate every image build)
docker run --rm -v "$PWD/ai-status":/src -w /src rust:1.100-alpine sh -c 'apk add -q musl-dev && cargo test'
# fastpi: layout check as the canary (desktop, Pixel 7, iPhone 14; canary-enable + canary-groups add ai-users first, remove/disable after): HOME_IP=$(dig +short "$(cut -d= -f2 Docker/Web-VPN/secrets/home-ip.env)") LOCAL_LOADER=1 node Docker/AI-Status/browser-test/layout.cjs <shots-dir>
# fastpi: loader.js is a single-file bind mount, rsync it with --inplace (a new inode is not seen by the running container until `docker restart open-webui`); Open WebUI serves a copy made at its start, so without a restart also `ssh ai-server-direct 'sudo docker exec -u root open-webui sh -c "cat /app/build/static/loader.js > /app/backend/open_webui/static/loader.js"'`
# ai-server: live check (bench = read-only, now; full = after the benchmarks, sends slots+1 small chat requests, PASS 2026-12-16)
bash ~/HomeLab-AI-Server/Docker/AI-Status/test-live.sh bench
bash ~/HomeLab-AI-Server/Docker/AI-Status/test-live.sh full
# fastpi, ~/HomeLab-AI-Server: TLS proxy rules incl. /ai-status
bash Docker/TLS-Proxy/test_proxy.sh
```
After an Open WebUI image update `post-update-check.sh Open-WebUI` also checks the pill (`pill.loader-tag`, `pill.loader-served`, `pill.status-service`).

## Encryption

Open WebUI's data (`webui.db`, uploads, vector DB) lives in a LUKS2 volume that unlocks at boot only inside the home LAN (Clevis + Tang on fastpi). Since 2026-12-14; unlock chain tested without reboot (locked → Tang unlock → mount → container start). Reboot test passed 2026-12-17 (hard reset, see Incidents; needed the loop-unit fix below); clean reboot test passed 2026-12-17 08:47 UTC after the shutdown-order fix (both volumes unlocked by Tang, Open WebUI healthy 251 s after `systemctl reboot`). Old plaintext volume and DB copies shredded, `fstrim` done.

| Part | What |
|---|---|
| Volume | `/srv/open-webui.luks` on the boot SSD (20 GiB file, LUKS2, argon2id, aes-xts), mapper `open-webui`, ext4 mounted at `/srv/webui`, data in `/srv/webui/data` (bind mount into the container). Not on the WD: old drive, never the only copy |
| Boot unlock | `open-webui-loop.service` (after `systemd-remount-fs.service`: a loop set up while `/` is still read-only stays read-only, ext4 then needs a manual journal recovery; seen after the crash 2026-12-17) attaches the file as a loop device → crypttab `open-webui UUID=… none luks,_netdev,nofail` → `clevis-luks-askpass.path` answers with the key from Tang (`http://192.168.1.2:7500`, signing key pinned by `thp`) → fstab `nofail,_netdev` mount → `open-webui-start.service` starts the container |
| Slots | 0 = recovery passphrase (owner's password manager), 1 = Clevis/Tang (token 0) |
| Shutdown order | `open-webui-start.service` (`RemainAfterExit=yes`, `ExecStop=docker stop`, After=`srv-webui.mount`, `docker.service` and `blk-availability.service`) stops Open WebUI first at every poweroff, then the volume unmounts; same for YaCy and `/srv/bulk` (`web-vpn-yacy-start.service`). Without the `blk-availability` order, lvm2's `blkdeactivate` unmounted both volumes while the containers still held them, the dm devices could not close and the reboot hung 30 min (Incidents). Check: `systemctl show -p After open-webui-start.service` lists `blk-availability.service`; shutdown takes ~3 s |
| Alerts | `scripts/health/ai-health` (timer, every minute, `/run/ai-health.prom`) exports Open WebUI/queue state, the two mounts and rasdaemon ECC/MCE counts; fastpi copies it with the idle file and Prometheus alerts (fastpi repo `Docker/grafana` README "AI stats"). Tests: `bash scripts/health/test_health.sh`; install: `sudo bash scripts/health/install.sh` |
| Tang down / outside the LAN | box boots, Open WebUI stays stopped; llama-server unaffected. Recovery: `sudo systemd-tty-ask-password-agent` + passphrase, or `sudo cryptsetup open /srv/open-webui.luks open-webui` |
| Files | `Docker/Open-WebUI/luks/` (units, `setup-fs.sh`); Tang: fastpi repo `Docker/Tang/` |
| Backup | none inside the volume: the premove copy and all 46 `webui.db.bak-*`/chroma `.bak` files deleted 2026-12-17 (they kept deleted chats), `fstrim` done, raw scan for the old test markers 0. Rule: DB copies only in `/run`, deleted in the same session |
| Trap | a stale `sck.*` in `/run/systemd/ask-password/` (left by a cryptsetup unit stopped while it waited) keeps `clevis-luks-askpass.path` firing until it hits the start limit (`failed`). Fix: `sudo rm` the stale socket (`ss -xlp` shows no owner), `sudo systemctl reset-failed clevis-luks-askpass.path clevis-luks-askpass.service`, `sudo systemctl start clevis-luks-askpass.path`. `/run` is cleared at boot |
| Discard (2026-12-14) | `luks/discard.sh`: LUKS2 flag `allow-discards` + crypttab `discard`, the loop device punches holes in the backing file (21 → 2.7 GB on disk after the first trim). `fstrim /srv/webui` after every purge/cleaner run and weekly (`fstrim.timer`); `purge/test.sh` scans the raw volume for the deleted markers (`purge/raw_scan.py`). Trade-off, accepted: whoever has the disk sees which blocks are free (cryptsetup FAQ), not what was in them. Left: file names in the ext4 journal until it wraps |
| Not encrypted | models, system, Docker logs (no chat text), `/tmp`; the running box: root (account `ai`) reads the mounted data, `ai-ops` does not. Protects a stolen or discarded disk, not a live box |

```bash
# ai-server: unlock test without reboot (Open WebUI stopped)
sudo docker stop open-webui && sudo umount /srv/webui
sudo systemctl stop 'systemd-cryptsetup@open\x2dwebui.service'     # locked
sudo systemctl start 'systemd-cryptsetup@open\x2dwebui.service'    # Clevis answers via Tang; mount + open-webui-start follow
sudo clevis luks list -d /srv/open-webui.luks
```

### WD Black 2 TB (`/srv/bulk`)
Whole partition LUKS2, formatted and mounted 2026-12-14 (`/srv/bulk`, YaCy data and `ai/image-bakeoff` on it). `/home/ai/bench` (740 MB) and `/home/ai/replay` (19.1 GB) moved here 2026-12-17 with `move-ai-data.sh` (`/srv/bulk/ai/`, symlinks at the old paths, byte and file counts equal, `fstrim /` done). Checked 2026-12-20: both symlinks on `/dev/mapper/bulk`, writable by `ai`, no plaintext leftovers; disk usage now 927 MB and 7.8 GB (replay grade files deleted 2026-12-17). Same unlock chain as Open WebUI, without the loop device.

| Part | What |
|---|---|
| Volume | `ata-WDC_WD2002FAEX-…-part1`, LUKS2 label `bulk` (argon2id, aes-xts 512), mapper `bulk`, ext4 `bulk-data` (`-m 0`) at `/srv/bulk`, mountpoint `chattr +i` while locked |
| Boot unlock | crypttab `bulk UUID=… none luks,discard,_netdev,nofail` → Clevis/Tang (thp pinned) → fstab `nofail,_netdev,noatime` → `remote-fs.target`. `discard` is a no-op on this hard disk |
| Slots | 0 = recovery passphrase (its own, not the Open WebUI one), 1 = Clevis/Tang |
| Scripts | `scripts/bulk-luks/`: `setup-bulk.sh` (`--check`, then format: drive serial as confirmation, passphrase on stdin, empty check), `finish-bulk.sh` (bind, crypttab, fstab, mount; idempotent), `move-ai-data.sh` (`--check`/`--move`) |
| Services on it | unit: `RequiresMountsFor=/srv/bulk`; container: no restart policy + a start unit `WantedBy=srv-bulk.mount` (like `open-webui-start.service`); while locked, bind mounts fail (immutable mountpoint) |
| Old drive | UDMA CRC errors from an old cable; never the only copy of anything that matters |

```bash
# fastpi, ~: format (owner), passphrase piped, never shown
sudo cat /root/ai-server-bulk-luks-recovery.txt | ssh ai-server 'sudo bash /home/ai/HomeLab-AI-Server/scripts/bulk-luks/setup-bulk.sh WD-WMAY00946629'
# ai-server: after all benchmark chains ended
sudo bash /home/ai/HomeLab-AI-Server/scripts/bulk-luks/move-ai-data.sh --check
```

## Chat backup

Nightly 04:30 UTC (`ai-webui-backup.timer`, `Persistent`) one copy of the chat data goes to `/srv/bulk/ai/webui-backup/current/` (LUKS WD, dir 700, files 600, root). Files in `Docker/Open-WebUI/backup/`. Owner 2026-12-17 (review H1: deleted chats must not survive in copies).

| Part | What |
|---|---|
| Content | `webui.db` via `VACUUM INTO` (consistent snapshot, no free pages: a deleted chat leaves no remains in it) and `uploads/`. Not the vector DB (`vector_db/`, `cache/`): derived data, it only serves file search and is rebuilt by re-uploading |
| Check | `integrity_check` = ok, `freelist_count` = 0, tables present; only then the old copy is replaced (two renames, then the old one deleted). Failed check: old copy stays, exit 3, no success time |
| Retention | exactly one copy; a chat deleted today is gone from it after the next night (≤ ~24 h). Deleted copy files stay only as ciphertext in the LUKS volume |
| Order | the unit is `After=` both purge services and runs `ai-purge-deleted` first, so the copy is made after the purge |
| Fail closed | `/srv/bulk` not a mountpoint: nothing is written, exit 2 (the locked mountpoint is also `chattr +i`) |
| Health | success time in `/var/lib/ai-webui-backup/last-success` (boot SSD, no chat data) → `ai_health_chat_backup_last_success_timestamp_seconds` in `/run/ai-health.prom` (0 = never) → fastpi alert `AiChatBackupOld` (> 36 h) |
| Never read | the script prints counts only (`--check`); nobody reads rows |

```bash
# fastpi, ~/HomeLab-AI-Server/Docker/Open-WebUI/backup: tests (fake data dir, fake mount), deploy, install
bash test.sh
rsync -a ./ ai-server-direct:HomeLab-AI-Server/Docker/Open-WebUI/backup/ && bash install.sh
# ai-server: run now / check the copy (counts only)
sudo systemctl start ai-webui-backup.service
sudo /usr/local/sbin/ai-webui-backup --check /srv/bulk/ai/webui-backup/current
```

### Restore
Test first in a temp path (does not touch the live data), tested 2026-12-17:
```bash
# ai-server: restore test
T=/srv/bulk/ai/restore-test; sudo install -d -m 700 $T; sudo cp -a /srv/bulk/ai/webui-backup/current/. $T/
sudo /usr/local/sbin/ai-webui-backup --check $T          # integrity_check ok, freelist 0, table counts
IMG=$(sudo docker inspect -f '{{.Config.Image}}' open-webui)
sudo docker run --rm --network none --read-only --cap-drop ALL -v $T:/restore:ro --entrypoint python $IMG -c "import sqlite3;c=sqlite3.connect('file:/restore/webui.db?mode=ro',uri=True);print(c.execute('pragma integrity_check').fetchone(), c.execute('select version_num from alembic_version').fetchone())"
sudo sqlite3 -readonly /srv/webui/data/webui.db 'select version_num from alembic_version'   # same version as the copy
sudo rm -rf $T
```
Real restore (data lost or corrupt; the version of the copy must match the running Open WebUI image):
1. `sudo docker stop open-webui`; keep the broken files: `sudo mv /srv/webui/data/webui.db /srv/webui/data/webui.db.broken; sudo rm -f /srv/webui/data/webui.db-wal /srv/webui/data/webui.db-shm`.
2. `sudo install -m 644 -o root -g root /srv/bulk/ai/webui-backup/current/webui.db /srv/webui/data/webui.db`; uploads: `sudo cp -a /srv/bulk/ai/webui-backup/current/uploads/. /srv/webui/data/uploads/`.
3. `sudo systemctl start open-webui-start.service` (or `sudo docker start open-webui`), wait for healthy; `purge/purge.py --dry-run` and `privacy_check.py` as usual. Chats deleted since the copy was made come back: ask the owners to delete them again.
4. Delete `webui.db.broken` (data: only with the owner's yes). File search over restored uploads needs a re-upload (vector DB is not in the copy).

## Data classes and where they live
Rule: public model files may stay unencrypted; everything else we download or produce goes to an encrypted volume or RAM.

| Class | Where | Encrypted |
|---|---|---|
| Model files (public downloads, incl. image models in `/srv/models/comfyui`) | `/srv/models` | no |
| Chats, uploads, vector DB | `/srv/webui` | LUKS (file on the boot SSD) |
| Chat backup (one copy, nightly) | `/srv/bulk/ai/webui-backup` | LUKS (WD) |
| Benchmark results with model answers, aider logs, replay transcripts and session DBs | `/srv/bulk/ai/bench`, `/srv/bulk/ai/replay` (symlinks at `/home/ai/bench`, `/home/ai/replay`; moved 2026-12-17, checked 2026-12-20) | LUKS (WD) |
| Search index (YaCy, private Robinson peer, `Docker/Web-VPN` section YaCy), crawls, downloaded documents | `/srv/bulk/yacy`, `/srv/bulk/…` | LUKS (WD); YaCy does not start while the WD is locked |
| Web-VPN pages and searches | RAM only: SearXNG cache tmpfs, `web-fetch` read-only, no volume; YaCy's query log and logs tmpfs, its Docker logging off | n/a |
| Scratch | `/tmp` (tmpfs) | RAM |
| ComfyUI inputs, outputs, temp files, job history (prompts) | container tmpfs (`/work`) and process memory; results copied into `/srv/webui` with their chat; removed once ComfyUI is idle and they are 2 min old (timer `ai-comfy-cleanup`, `Docker/ComfyUI/cleanup/`) | RAM |
| Image bake-off samples and logs | `/srv/bulk/ai/image-bakeoff` | LUKS (WD) |
| Secrets (`Docker/*/secrets/`: API key, OIDC secret, TLS key, VPN env) | boot SSD, 600 | no: needed before Tang (llama-server, Web-VPN, TLS); rotate all on disk loss or disposal. llama and web-fetch keys rotated 2026-12-17 (old ones leaked into work transcripts; old key 401 everywhere) |
| Docker logs (`json-file`, 3 × 10 MB), journald | boot SSD | no: timings and counts only, no chat or prompt text (checked 2026-12-14) |

## Incidents
| Date | What | Result |
|---|---|---|
| 2026-12-17 13:28 UTC | web search down ~3 h: a VPN server stopped answering our WireGuard handshake (server pingable, our key and clock fine, the other VPN tunnel fine); the exit watch kept search off (fail closed) | Web-VPN now has three provider-owned servers (exits checked: the provider's own network) in `VPN_SERVER_HOSTNAMES` (private, `.env`) (gluetun picks one per connection and another after a failed health check); unpinned "any server in the country" was tried and refused by the exit check, because the provider runs some servers in partner networks (not its own network). After a gluetun recreate, start the search containers with `docker compose up -d` in `Docker/Web-VPN` (they keep the old netns) |
| 2026-12-17 01:11 UTC | hard reset during the first image bake-off (journal ends 01:10:47, no clean shutdown); the boot before had 36 corrected memory errors, a machine check was logged at the next boot | after the boot `/srv/webui` was not mounted: the loop device had been attached while `/` was still read-only → `open-webui-loop.service` now waits for `systemd-remount-fs.service` (commit `3a755c1`), Open WebUI up again, the unlock reboot test passed with it. `rasdaemon` installed. Decoded later: all events are corrected (UC=0): stuck cells on one module (details in the private notes); ECC kept the data intact. Mitigation, permanent (owner 2026-12-17: the module swap stays optional, only if errors grow): bad pages soft-offlined, rasdaemon offlines a page after 2 corrected errors in 24 h (`/etc/default/rasdaemon`), a boot rule reserves the bad pages (`/etc/default/grub.d/90-badram.cfg`); the health alert counts only uncorrected machine checks (`f0ee4d0`). Image work resumed the same day with the GPU capped at 150 W (`scripts/gpu-power/`): ~75 min of supervised image load and the load tests without a reset |
| 2026-12-17 08:12 UTC | first clean `systemctl reboot` after the shutdown-order change hung 30 min: lvm2 `blk-availability` (`blkdeactivate`) unmounted `/srv/webui` and `/srv/bulk` while Open WebUI and YaCy still ran, the dm devices could not close, systemd waited for them until the 30-min `reboot.target` timeout forced the reboot (no data loss: `webui.db` quick_check ok) | both start units ordered `After=blk-availability.service` (commits `bfe236a`, `5f29354`); second reboot: shutdown in ~3 s, all healthy |

## Stats
Grafana dashboard **AI** (`https://grafana.holy-grail.ch/d/ai-stats`, LAN + VPN): tok/s per model, tokens per hour/day, model on the GPU and switches, busy/queue, VRAM, GPU load, wall power, Wh per 1,000 tokens. Counts only, no chat text, no user names.

| Part | What |
|---|---|
| llama.cpp | `metrics = true` in `models.ini` `[*]`; router `/metrics?model=<id>` per loaded model (key needed), `/models` for loaded/unloaded |
| GPU | `dcgm-exporter`, collects every 1 s (`-c 1000`; default 30 s showed a stale load) (no `SYS_ADMIN`: only `DCGM_FI_PROF_*` needs it, not on GeForce) |
| Pull | fastpi user service `ai-stats` (fastpi repo `Docker/grafana/ai-stats`, Rust) every 15 s → `ai_stats.prom` for node-exporter, label `scope="ai"`; wall power from Home Assistant's `sensor.ai_power` (InfluxDB). Never wakes ai-server; no firewall opening needed |
| Access | Grafana datasource `prometheus-ai` goes through `ai-prom-proxy` (prom-label-proxy, only `scope="ai"`) |

llama.cpp has no request counter: usage is in tokens. Requests per user and model: Open WebUI Analytics.

## Tuning
`Docker/Llama-Cpp/models.ini`, per model: `n-cpu-moe` (expert layers kept in RAM; lower = faster until the 12 GB card is full), `ctx-size`, `threads`, `threads-batch`, `batch-size`, `ubatch-size`, `spec-draft-model`, `spec-draft-n-max`.

Measured with a ~10k-token coding prompt (explain + refactor, no prompt cache), 300 generated tokens, 64k context, GPU memory = peak:

| N_CPU_MOE | ubatch/batch | threads/-tb | MTP | prompt tok/s | gen tok/s | GPU memory |
|---|---|---|---|---|---|---|
| 40 | 512/2048 | 20/20 | - | 199 | 32.0 | 5.0 GB |
| 34 | 512/2048 | 20/20 | - | 227 | 34.1 | 8.4 GB |
| 30 | 512/2048 | 20/20 | - | 260 | 36.2 | 10.6 GB |
| 30 | 2048/2048 | 20/20 | - | 653 | 35.6 | 11.3 GB |
| 32 | 4096/4096 | 20/20 | - | 918 | 34.0 | 10.8 GB |
| 32 | 4096/4096 | 16/16 | - | 922 | 34.2 | 10.8 GB |
| 32 | 4096/4096 | 20/40 | - | 900 | 34.6 | 10.8 GB |
| 32 | 4096/4096 | 10/20 | - | 921 | 31.3 | 10.8 GB |
| 36 | 4096/4096 | 20/20 | n=2 | out of memory | - | - |
| 38 | 2048/2048 | 20/20 | n=2 | 519 | 41.4 | 9.7 GB |
| **38** | **4096/4096** | **20/20** | **n=2** | **792** | **41.2** | **11.1 GB** |

Chosen then: last row. Large ubatch quadruples prompt speed, MTP draft adds ~20 % generation speed (about 70 % of drafts accepted), threads barely matter. A 52k-token prompt runs at 828 tok/s with 11.1 GB used (1.1 GB free).

**Live since chain F/G (2026-12-16):** 3 slots × 64k (`parallel 3`, `ctx-size 196608`), `n-cpu-moe 38`, MTP draft off (draft + 3 slots did not load), `cache-ram 32768` (a continued chat's second turn waits 0.7 s instead of 8.5 s), `stop-timeout 600`, `reasoning-budget 8192`; one user: prompt ~680 tok/s, generation 34 tok/s, VRAM peak ~10 GB (all numbers: [docs/benchmarks.md](docs/benchmarks.md)). The table above and the Resource split numbers with MTP are the 1-slot setup before.

Uncensored model, same flags (router mode, prose prompts, thinking off): 9k-token prompt 970 tok/s, gen 33–34 tok/s (main 31 on the same short prompt), MTP drafts 41–52 % accepted, GPU memory peak 11.1 GB.

Chat thinking budget (2026-12-16, `scripts/bench/chat-budget/budget.py`, HumanEval+ first 20 + 10 fixed questions × 4 rounds): 1,024 / 1,536 / 2,048 / 8,192 tokens all 20/20 and 40/40; average time to the full answer 8.9 / 9.7 / 9.5 / 9.0 s. Chosen 1,024 for main and Uncensored (fastest, same quality; bounds the worst case); Qwen4 Deep and Code keep 8,192. Details: `docs/specs/default-chat.md`.

## Resource split
Where each model's parts live (measured live 2026-12-14 on the loaded `qwen4-35b-a3b`; the other models were not loaded, a benchmark was running; their rows come from `models.ini` and the tuning runs).

| | `qwen4-35b-a3b` (main) | `qwen4-35b-a3b-uncensored` | `qwen3.8-flash-next` | `laguna-s-2.1` |
|---|---|---|---|---|
| Disk `/srv/models` (SSD) | 36.2 GB weights (24.7 + 11.5 GB) + mmproj 0.9 GB + MTP draft 2.0 GB; folder 37 GB | 36.2 GB weights; shard 2 and mmproj hardlinked to the main's (folder 24 GB unique); shares the MTP draft | 111.3 GB, 4 shards (folder 104 GiB), no MTP | 73.4 GB, 3 shards (folder 69 GiB), no MTP |
| GPU VRAM (12 GB card) | attention, shared experts, routed experts of 10 of 48 layers, KV cache q8_0 at 64k ctx, MTP draft, 4096-token compute buffers; peak 11.1 GB (nvidia-smi 11,098 MiB of 12,288 MiB) | same layout, peak 11.1 GB | attention + shared experts + KV cache, all routed experts in RAM (`n-cpu-moe = 48`); peak ≤ 11.3 GB when tuned | same, `n-cpu-moe = 48` |
| System RAM (256 GB) | routed experts of 38 layers (`n-cpu-moe = 38`), memory-mapped: process 33.8 GB RSS (31.6 GB mapped weights, 1.4 GB anonymous); the box shows 7 GB used, 236 GB page cache (all model files stay cached) | same layout (not loaded now) | nearly all of its weights (about 100 GB) | nearly all of its weights (about 70 GB) |
| CPU threads | 20 generation + 20 batch, of 20 cores / 40 threads (10/20 was 8 % slower for generation, 16 or 40 no gain) | same | same | same |
| Measured speed | 1 slot with MTP (until 2026-12-16): prompt 792 tok/s at 10k tokens (up to 1160 on other prompts), 828 at 52k; generation 41 tok/s with MTP (35.8 without). Live with 3 slots, no MTP: prompt ~680, generation 34 tok/s | prompt 970, generation 33-34 tok/s | evaluation, not benchmarked here yet | evaluation, not benchmarked here yet |

The Q6 variant (`/srv/models/qwen4-35b-a3b-q6`, 49 GB on disk) is not in `models.ini`: not live.

| GPU / memory | Value |
|---|---|
| Card | RTX 3060 12 GB, GA106: 3584 CUDA cores (28 SMs x 128), 112 Tensor cores (3rd gen, 4 per SM), 28 RT cores (2nd gen, 1 per SM). Source: NVIDIA RTX 3060 page (CUDA cores, core generations); per-SM counts from the GA10x architecture |
| What inference uses | CUDA cores and Tensor cores (cuBLAS matrix multiplies, FlashAttention). **RT cores are not used** (ray tracing hardware, no role in LLMs) |
| GPU memory bandwidth | 360 GB/s (192-bit GDDR6) |
| System memory bandwidth | DDR4-2133, 4 channels x 8 B x 2133 MT/s = 68 GB/s theoretical |
| Consequence | Generation is bound by memory bandwidth: the experts in RAM are read at most at 68 GB/s (and shared with the other threads), the GPU part at 360 GB/s. Fewer experts in RAM (lower `n-cpu-moe`) = faster, until the 12 GB card is full |
