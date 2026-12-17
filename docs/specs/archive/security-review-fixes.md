# Security review fixes (2026-12-14)

Fixes from the private security/privacy review (notes, 2026-12-14) that need no owner decision. The owner's items (Cloudflare route, Claude access rule, log retention, plug, router DNS) are staged in the private notes.

## What it does now
- OIDC back-channel to `sso.holy-grail.ch` over the LAN (`extra_hosts` → Traefik 192.168.1.2), never via Cloudflare; host DNS = AdGuard only.
- Firewall `scripts/firewall/`: `DOCKER-USER` allow-list (ingress by original port, egress per container), IPv6 guard for the published ports, persisted with `netfilter-persistent`.
- Voice off: user permissions `chat.stt/tts/call` false (`voice_off.py`, compose seed).
- Discards end-to-end in the LUKS volume (`luks/discard.sh`), `fstrim` after every purge/cleaner run, raw-volume scan in `purge/test.sh`.
- SearXNG engines: DuckDuckGo, Brave, Qwant only.
- Host: sshd forwarding limited, bazzite key `from=` LAN, Docker `live-restore`, snapd masked (`hwctl` removed), `apt_news` and `fwupd-refresh.timer` off; old secret copies in `/home/ai/backups` shredded.
- `privacy_check.py`: banner id fixed, voice permissions, activity and user directory checks (directory = WARN, no setting in 0.14).

## Done-list
- [x] Open WebUI resolves `sso.holy-grail.ch` to 192.168.1.2; discovery, JWKS (200), token (400 invalid_client) and userinfo (401) reached with valid TLS; login redirect 302 to the authorize URL
- [x] Host DNS 192.168.1.2 only; apt update, NTP, fresh SSH work after the change
- [x] From beefy (LAN): the loopback-bound ports blocked, the queue port answered (as planned then); from fastpi all answer; IPv6 link-local blocked (ports: private port map)
- [x] Inside containers: Open WebUI reaches only Traefik :443 and llama; llama-server, dcgm, aider-proxy no internet; aider-proxy → llama 401 (bench path intact)
- [x] Drops logged (`ai-fw-drop-in/out`), rules in `/etc/iptables/rules.v4/v6`
- [x] `privacy_check.py` green incl. voice permissions and banner
- [x] `purge/test.sh` green incl. raw volume scan (0 blocks outside the ext4 journal and DB copies)
- [x] SearXNG with the new settings loads exactly duckduckgo, brave, qwant (offline container)
- [ ] Reboot test (rules and discard flag after a boot): with the pending LUKS reboot test

## Decisions
- 2026-12-14: DNS AdGuard only, no router fallback (resolved sticks to a fallback; everything on ai-server needs fastpi anyway).
- 2026-12-14: discard accepted: reveals which blocks are free, not their content (cryptsetup FAQ); continuous `discard` mount option not used, `fstrim` after each purge run instead.
- 2026-12-14: Wikipedia, Startpage, Mojeek not in SearXNG (contact URL needed / inactive upstream).
- 2026-12-14: Open WebUI `cap_drop`, read-only rootfs and the bench's unpinned `alpine/socat` left for later: risk to the running stack and benchmarks.
- 2026-12-14: snapd masked instead of purged (`ubuntu-server` depends on it; reversible with `systemctl unmask`).
