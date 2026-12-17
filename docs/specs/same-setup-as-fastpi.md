# Same project setup, updates and rollback as fastpi and beefy

## Goal
ai-server's Docker projects follow the same template, container rules and secret handling as fastpi and beefy, and update themselves weekly with automatic rollback; a failed or rolled-back update notifies the owner.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Every project in `Docker/` has the 4 template files (sectioned compose, `.env.example` = `.env` without secret values, `.env` gitignored, own `.gitignore`), `COMPOSE_PROJECT_NAME` = folder name lowercase; Llama-Task and TLS-Proxy gaps closed without recreating containers under a new project name | template test over all projects; `docker compose ls` names unchanged |
| 2 | `policy_check.py` identical to fastpi's; ai-server exceptions (GPU, root where unavoidable) in `Docker/_global/policy-exceptions.toml` (the copied script's own default, as on fastpi), each with a reason; 0 violations, 0 stale exceptions | the real command on ai-server |
| 3 | `Docker/CUSTOMIZATIONS.md` + `post-update-check.sh` with one check per customization (existing `post-update.d` checks moved in) | `post-update-check.sh all` green |
| 4 | `update-project.sh` identical to fastpi's; rollback drill on one project (`TEST_FORCE_FAIL=1`) restores image and data | drill output |
| 5 | Weekly unattended update: ai-server woken by fastpi (like tower's maintenance wake), digests behind the pinned tags updated per project with rollback, then OS packages (unattended-upgrades; Docker engine and NVIDIA driver excluded), reboot only when required and checks pass, back to idle-off | first real run's log; metrics |
| 6 | Notification: a failed update, a rollback, a reboot that did not come back healthy or a missed weekly run → Telegram + email through fastpi's Alertmanager (metrics `ai_server_maintenance_*` written by the fastpi wake script, rules `ai-server-maintenance.yml`) | forced failure → alert arrives |
| 7 | Parity test: the shared scripts differ from fastpi's copies → test fails | test |
| 8 | One-way updates (Open WebUI DB migrations, llama.cpp minor with re-benchmark, NVIDIA driver) are never automatic: listed in the weekly digest instead | digest shows them |
| 9 | Docs: README (Updates), CUSTOMIZATIONS, host file line | review |

## Untouched
- Never read chat data; updates touch images and packages only.
- `ai-ops` stays restricted; updates run as root on ai-server (systemd timer), not through Claude.
- Pinned version bumps stay by hand (weekly digest), as on fastpi.

## Decisions
- 2026-12-17 owner: "same setup on ai-server and on tower, so that the projects aren't set up insecure or different and secrets don't leak"; "updating everything possible automatically, with rollback, as all other things; on fail, notify me".
- 2026-12-17 owner: shared scripts as identical copies + parity test (2A).
- 2026-12-17 (best practice, owner asked): updates run by a root systemd timer on ai-server itself (like unattended-upgrades and fastpi/beefy's auto-update), not by Claude; `ai-ops` stays read-only for updates (least privilege).
- 2026-12-17 owner OK ("as you recommend"): weekly maintenance wake instead of nightly; spec approved.
- 2026-12-17 owner (A): images of rows that update automatically drop the `@sha256` pin and keep only the tag, as on fastpi's auto rows; the digest behind the tag moves on ai-server, a failed update rolls back. DB-migrating or one-way rows (notify) keep their digest pin.
- 2026-12-17 owner: exceptions in `Docker/_global/policy-exceptions.toml` (fastpi's layout, so the copy stays identical); alerts from `ai_server_maintenance_*` metrics written by the fastpi wake script (it alone sees the whole run, including the health after a reboot) with rule file `ai-server-maintenance.yml`, not from ai-stats; ai-server's own `auto_update.prom` is not republished on fastpi (its 2-day `AutoUpdateNotRunning` would fire every week); `ai-ops update-status` (read-only) lets the wake script read the run's result.
