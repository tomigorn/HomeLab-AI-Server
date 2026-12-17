# AI stack on ai-server

## Goal
Local LLM for chat and coding on ai-server: Qwen4-35B-A3B in llama.cpp (`server-cuda`, experts in RAM) on the RTX 3060, Open WebUI at `ai.holy-grail.ch` behind Authentik, an OpenAI-compatible API for coding tools on LAN and VPN. Idle power-off and web wake come later (`ai-server-waker`, fastpi repo).

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | ✅ apt full-upgrade incl. security, rebooted, `dpkg --audit` clean (2026-12-13) | command |
| 2 | ✅ NVIDIA driver `595-server-open` (`ubuntu-drivers install --gpgpu`) + `nvidia-utils-595-server`; `nvidia-smi` shows RTX 3060 12 GB (2026-12-13) | `nvidia-smi` |
| 3 | vBIOS `94.06.14.40.45` (EVGA `3842:3657`, device `2503` = non-LHR) compared with the stock EVGA vBIOS on TechPowerUp; backup `nvflash --save` stored off the box; result noted in README | file + README |
| 4 | WD Black 2 TB: SMART long self-test passed, then one partition, mounted `/srv/bulk` (`nofail`); since 2026-12-14 LUKS2 + Clevis/Tang (README Encryption) | `smartctl -a`, `findmnt` after reboot |
| 5 | Crucial MX300 1 TB: SMART ok, one ext4 partition, `/srv/models` by UUID (`nofail`) | `smartctl -a`, `findmnt` after reboot |
| 6 | Docker CE + Compose (official Docker apt repo) and NVIDIA Container Toolkit; `docker run --gpus all … nvidia-smi` works | command |
| 7 | llama.cpp `server-cuda` image (pinned digest) serves Unsloth Qwen4-35B-A3B Q4 GGUF from `/srv/models`, `--n-cpu-moe`, 64k context; tok/s measured and noted | `curl /v1/chat/completions`, `llama-bench` numbers in README |
| 8 | API: `/v1` with bearer key, reachable from LAN + VPN only (`local-networks@file`), 403 from outside | curl from fastpi with/without key; outside test |
| 9 | Open WebUI on ai-server, pinned, at `https://ai.holy-grail.ch` via fastpi Traefik + `authentik@file`; only Authentik group `ai-users` (owner in it) | verifier: real login as owner, chat answer; login as non-member refused |
| 10 | Coding tool: OpenCode on Bazzite configured against the API, one real edit done | owner runs it, transcript |
| 11 | Repo per fastpi template (compose banners, `.env.example`, `.gitignore`, fixed container IPs), README with setup, ports, commands | review |
| 12 | Host file `hosts/ai-server.md` updated (drives, plug, WoL facts) | read |

## Untouched
- fastpi edge stack keeps running: only a new Traefik dynamic file for `ai.holy-grail.ch` (hot reload, `docker logs traefik` clean, smoke test green).
- Boot SSD layout; netplan/sshd config.
- vBIOS is not flashed (separate yes).
- Home Assistant plugs other than `switch.ai_socket`.

## Decisions (2026-12-13)
- Own repo `HomeLab-AI-Server` (public, strict) on fastpi `~/HomeLab-AI-Server`; fastpi repo holds only the Traefik route and later the Waker.
- Wipe Crucial and WD Black OK (both exFAT, no data needed); WD long self-test first.
- Open WebUI `ai.holy-grail.ch` (Cloudflare record created by owner), Authentik, owner only via group `ai-users`; API LAN + VPN with bearer key.
- Coding check: OpenCode on Bazzite + curl from fastpi.
- Waker / 30 min idle: separate later spec `ai-server-waker`.
- Defaults: vBIOS read-only check; driver per `ubuntu-drivers --gpgpu`; Unsloth Q4, `--n-cpu-moe`, 64k ctx; Open WebUI runs on ai-server.
- Power: Tuya plug "ai" in HA (`switch.ai_socket`, cloud integration, standby 7.1 W). BIOS Restore on AC Power Loss = Power On (owner). WoL works after a clean shutdown (~126 s), not after a power cut. Remote power-on fallback (HA webhook: plug off 60 s → on) goes into `ai-server-waker`.
