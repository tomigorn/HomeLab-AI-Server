# Web-VPN
Web search for the uncensored model. Every request it causes (search, page, DNS) leaves the house only through a ProtonVPN WireGuard tunnel (gluetun). No tunnel, no web: search fails instead of going direct. The main model has no web search.

**State 2026-12-14: paused.** Built and tested; stopped until the tunnel has its own WireGuard key (section Key). Until then web search answers "no results".

## How it works
| Part | What |
|---|---|
| `gluetun` (`web-vpn-gluetun`, `172.30.10.20`) | tunnel, kill switch, DNS (`127.0.0.1:53`, upstream through the tunnel); server `VPN_SERVER_HOSTNAMES` in `.env`. Host firewall: out only udp/51820 (README Network and firewall) |
| `searxng` (`web-vpn-searxng`) | metasearch, in gluetun's netns, listens on `127.0.0.1:8080` only; no query logging, no limiter, JSON on. Engines (2026-12-14): only DuckDuckGo, Brave, Qwant (`keep_only` in `searxng/settings.yml`); no Google or Bing. Startpage and Mojeek are inactive upstream, Wikipedia needs a contact URL in every request |
| `web-fetch` (`web-vpn-fetch`, Rust, `web-fetch/`) | in gluetun's netns. `:8088` API for Open WebUI (bearer key): `POST /search` asks SearXNG and loads the top pages, `POST /load` loads given URLs. `:8089` `GET /status` (tunnel, exit IP, SearXNG), published as host `:9401` |
| Open WebUI | `WEB_SEARCH_ENGINE=external` → web-fetch `/search`, page text comes back as the result (`BYPASS_WEB_SEARCH_WEB_LOADER`), so Open WebUI never resolves or opens a result URL itself. URLs pasted into a chat: `WEB_LOADER_ENGINE=external` → `/load` |

web-fetch refuses everything but http/https, URLs with credentials, local names (no dot, `.lan`, `.local`, `.homelab`, …) and any target that is not a public address, checked on every DNS answer (through the tunnel resolver) and on every redirect (max 5). Limits per page: 12 s, 2 MiB, 6000 characters of text; at most 5 results, 20 URLs per call. It logs counts only, never queries or URLs.

### Who may reach what (`gluetun/post-rules.txt`)
| From | To | |
|---|---|---|
| Open WebUI `172.30.10.11` | `:8088` web-fetch | allowed |
| host via published `127.0.0.1:9401`, fastpi via the TLS proxy `:9444` | `:8089` status | allowed |
| anything else on network `ai` | any port of `172.30.10.20` (incl. DNS, control server, SearXNG) | dropped |
| web-fetch (uid 65060), SearXNG (uid 977) | anything over `eth0` (LAN, other containers) | rejected: they only reach the tunnel and `127.0.0.1` |

Only the uncensored model searches: model capability `web_search` true there, explicitly false on the main model (missing = true). The uncensored model uses legacy function calling with `builtin_tools` off: Open WebUI's native `fetch_url` tool would open URLs from the home IP.

## Checks and alerts
| What | Where |
|---|---|
| Container health | gluetun built-in; SearXNG and web-fetch also need `eth0` in their netns (old netns after a gluetun restart = unhealthy) |
| netns watch | ai-server `web-vpn-netns-watch.timer` (30 s, `web-fetch netns-watch`): gluetun healthy and a container in an old netns → `docker restart` it, max 2 per 10 min, then gives up (alert below) |
| Status pull | fastpi `ai-stats` (fastpi repo `Docker/grafana/ai-stats`) reads `/status` through the TLS proxy `:9444` (client cert) every 15 s → `ai_webvpn_*`; exit IP compared with the home IP |
| Alerts | `AiWebVpnExitIsHome` (critical), `AiWebVpnDown` (warning, 15 min, only while ai-server is up and not paused), `AiWebVpnPaused` (weekly line): fastpi repo `Docker/grafana/prometheus/rules/ai-stats.yml` |

Paused = no `secrets/wireguard_private_key` on fastpi: a known state, not an outage.

## Key
Needs its own ProtonVPN WireGuard config: **never mouse's key**. One key used from two places knocks the other tunnel (tested 2026-12-14: mouse's forwarded port changed 40 s after this tunnel came up; port-updater repaired it).

1. Proton account: a new WireGuard configuration just for this tunnel (no port forwarding needed); copy only its `PrivateKey`. Server stays `VPN_SERVER_HOSTNAMES` (Switzerland, never mouse's `node-ch-07`).
2. fastpi: `install -m 600 /dev/stdin Docker/Web-VPN/secrets/wireguard_private_key` (paste the key, Ctrl-D), then deploy and start (below).

## Deploy
| Step | Command |
|---|---|
| Secrets (fastpi, first time) | `secrets/web-fetch.env` (`API_KEY=` 64 hex, same value as `EXTERNAL_WEB_SEARCH_API_KEY` and `EXTERNAL_WEB_LOADER_API_KEY` in `Open-WebUI/secrets/open-webui.env`), `secrets/searxng.env` (`SEARXNG_SECRET=` 64 hex), mode 600 |
| Copy (fastpi, `~/HomeLab-AI-Server`) | `rsync -a --exclude target Docker/Web-VPN ai@ai-server:HomeLab-AI-Server/Docker/` |
| Start (ai-server, `~/HomeLab-AI-Server/Docker/Web-VPN`) | `sudo docker compose up -d --build` |
| netns watch (ai-server, once and after a web-fetch change) | `id=$(sudo docker create web-fetch:1.0.0) && sudo docker cp $id:/web-fetch /tmp/web-fetch && sudo docker rm $id && sudo install -m 0755 /tmp/web-fetch /usr/local/bin/web-fetch && sudo rm /tmp/web-fetch && sudo install -m 0644 systemd/web-vpn-netns-watch.* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now web-vpn-netns-watch.timer` |
| Stop (pause) | `sudo docker compose stop` |
| Look | `curl -s 127.0.0.1:9401/status`, `sudo docker exec web-vpn-gluetun iptables -L INPUT -n -v`, `journalctl -u web-vpn-netns-watch -n 20` |
| Tests | `docker build` runs them (stage `test`); on a dev box `cargo test` in `web-fetch/` |

## Tested 2026-12-14
| Check | Result |
|---|---|
| Exit IP | `79.135.104.15` (Proton, Zurich), not the home IP |
| DNS | containers use `127.0.0.1` (gluetun); capture on `eno2` while up: 874 packets, all to the VPN endpoint, no DNS, nothing else |
| Tunnel without handshake | search and load return nothing; `eno2`: only 91 handshake packets to the endpoint |
| Allow-list | Open WebUI → `:8088` works; host, llama-server, `:8080`, `:8000`, `:53` dropped; status via `:9401` works |
| Refusals | of 12 URLs only `example.org` loaded: LAN, loopback, `169.254.169.254`, `localhost`, `llama-server`, `localtest.me` / `10.0.0.1.nip.io` (public names → private address), `file:`, `[::1]` refused |
| Search | 3 results with page text in 1.4 s (throwaway netns without VPN, test query only: the shared-key tunnel had been stopped) |
| netns watch | restarts a container outside gluetun's netns, gives up after 2 restarts in 10 min |
