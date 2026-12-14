# AI stats: tok/s per answer and a usage dashboard

## Goal
Users see how fast the current model answers (tok/s) in the web chat and, where possible, in VS Code; a dashboard shows live speed per model, usage over time, model switches and power, without any chat content.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Web chat: every answer shows prompt tokens, generated tokens, prompt tok/s and generation tok/s (Open WebUI's own usage info if 0.14 shows llama.cpp `timings`, else an Open WebUI filter function) | verifier screenshot as a normal user |
| 2 | Prometheus (fastpi) scrapes the llama router `/metrics` (key from a secret file, never in a repo), GPU metrics from ai-server (nvidia exporter, pinned), and already has `sensor.ai_power` via HA | targets up |
| 3 | Grafana dashboard "AI": live tok/s (prompt, generation) per model, requests and tokens per hour/day per model, active model and switches, queue/busy, VRAM, wall power, Wh per 1k tokens | dashboard screenshot |
| 4 | Usage per user and model as COUNTS only (requests, tokens) from Open WebUI, no chat text: per-user panel admin-only, totals for `ai-users` | screenshots as admin and as user |
| 5 | Access: dashboard behind SSO; `ai-users` see the AI dashboard (totals), admins all | real login member / non-member |
| 6 | VS Code: per extension (Continue, Cline) what it shows (tokens, tok/s); documented in the wiki manual with the dashboard link (Simple Browser panel) | review |
| 7 | README, roadmap, wiki manual updated | review |

## Untouched
- No chat content leaves Open WebUI; `ENABLE_ADMIN_CHAT_ACCESS` stays off.
- No Traefik/Authentik restart.

## Decisions (2026-12-14)
- Grafana + Prometheus already run on fastpi: reuse them (standard, no new stack).
- Counts only; per-user view admin-only (privacy of friends).

## Status (2026-12-14)
| # | State |
|---|---|
| 1 | ✅ built-in ⓘ shows raw llama.cpp `timings`; owner wanted it readable → global filter `answer_stats`: footer at the bottom of each answer (owner: bottom, not above); inlet strips it from the history, checked with a 2-turn chat (repeat-your-reply test, prompt grew only by the new message) |
| 2 | ✅ host-side pull `ai-stats` on fastpi (no firewall change), `dcgm-exporter` pinned on ai-server, power from InfluxDB (`sensor.ai_power` was not in Prometheus) |
| 3 | ✅ dashboard `ai-stats`; llama.cpp has no request counter → usage in tokens, requests per model in Open WebUI Analytics |
| 4 | ✅ per-user: Open WebUI Admin → Analytics (built in, admins only); Grafana has totals only |
| 5 | 🔨 admins + homelab-users: live. ai-users: Grafana org `AI` + datasource through `ai-prom-proxy` (only `scope="ai"`) staged; needs org creation (Grafana admin login) and the Authentik binding (owner's yes). Grafana is LAN + VPN only |
| 6, 7 | ✅ docs |
