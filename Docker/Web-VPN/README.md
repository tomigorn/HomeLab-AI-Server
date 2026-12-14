# Web-VPN
Web search for every model (main, uncensored, future ones), plus our own private search index (YaCy). Every request it causes (search, page, DNS, crawl) leaves the house only through a WireGuard tunnel to the VPN provider (gluetun). No tunnel, no web: search fails instead of going direct.

**State 2026-12-14: paused.** Built and tested; stopped until the tunnel has its own WireGuard key (section Key). Until then web search answers "no results".

## How it works
| Part | What |
|---|---|
| `gluetun` (`web-vpn-gluetun`, `172.30.10.20`) | tunnel, kill switch, DNS (`127.0.0.1:53`, upstream through the tunnel); server `VPN_SERVER_HOSTNAMES` in `.env`. Host firewall: out only udp/51820 (README Network and firewall) |
| `searxng` (`web-vpn-searxng`) | metasearch, in gluetun's netns, listens on `127.0.0.1:<port>` only; no query logging, no limiter, JSON on. Engines (2026-12-14): our YaCy (`search_mode: local`, weight 0.8), DuckDuckGo, Brave, Qwant (`keep_only` in `searxng/settings.yml`); no Google or Bing. Startpage and Mojeek are inactive upstream, Wikipedia needs a contact URL in every request |
| `yacy` (`web-vpn-yacy`) | own search index, private Robinson peer (no P2P), in gluetun's netns, listens on `127.0.0.1:<port>` only; data on the encrypted WD `/srv/bulk/yacy`. Section YaCy |
| `web-fetch` (`web-vpn-fetch`, Rust, `web-fetch/`) | in gluetun's netns. `:8088` API for Open WebUI (bearer key): `POST /search` asks SearXNG and loads the top pages, `POST /load` loads given URLs. `:8089` `GET /status` (tunnel, exit IP, SearXNG, YaCy: up, documents, crawl queue, paused), published as host `<port>` |
| Open WebUI | `WEB_SEARCH_ENGINE=external` → web-fetch `/search`, page text comes back as the result (`BYPASS_WEB_SEARCH_WEB_LOADER`), so Open WebUI never resolves or opens a result URL itself. URLs pasted into a chat: `WEB_LOADER_ENGINE=external` → `/load` |

web-fetch refuses everything but http/https, URLs with credentials, local names (no dot, `.lan`, `.local`, `.homelab`, …) and any target that is not a public address, checked on every DNS answer (through the tunnel resolver) and on every redirect (max 5). Limits per page: 12 s, 2 MiB, 6000 characters of text; at most 5 results, 20 URLs per call. It logs counts only, never queries or URLs.

### Who may reach what (`gluetun/post-rules.txt`)
| From | To | |
|---|---|---|
| Open WebUI `172.30.10.11` | `:8088` web-fetch | allowed |
| host via published `127.0.0.1:<port>`, fastpi via the TLS proxy `<port>` | `:8089` status | allowed |
| anything else on network `ai` | any port of `172.30.10.20` (incl. DNS, control server, SearXNG) | dropped |
| web-fetch (uid 65060), SearXNG (uid 977), YaCy (uid 100) | anything over `eth0` (LAN, other containers) | rejected: they only reach the tunnel and `127.0.0.1` |
| SearXNG (search), web-fetch (status, crawl start) | YaCy `127.0.0.1:<port>` | allowed, inside the netns only; admin pages need the password (`secrets/yacy.env`, HTTP digest), localhost alone is no admin |

Every model searches (owner 2026-12-14): capability `web_search` true and `builtin_tools` false on both models and in `models.default_metadata` (new models inherit it), `function_calling` legacy in the models and in `models.default_params`. Open WebUI's native `fetch_url` tool would open URLs from the home IP; native mode with `builtin_tools` false injects no tool at all, and the search handler only runs in legacy mode, so a switch in chat controls means no search, never a direct fetch.

## YaCy (own index)
Our own search index for niche results (Swiss law, tax and government, homelab and AI docs) that the big engines rank low. SearXNG asks it next to DuckDuckGo, Brave and Qwant.

| What | How |
|---|---|
| Image | `yacy/yacy_search_server:latest@sha256:0c54…` (1.942, 2026-12-11), uid 100, read-only root, `cpus: 4`, `mem_limit: 12g`, heap 8 GB |
| Robinson, private peer | `yacy/settings.conf` → `cluster.mode=privatepeer`, no index distribution or receive, no remote crawl, no seed upload, remote search off; own network unit `yacy/yacy.network.private.unit` (no DHT, no seed-list bootstrap, no update servers); no UPnP, no heuristics, no auto crawl, no LLM log reports; random peer name |
| Data | `/srv/bulk/yacy` (LUKS WD), bind without `create_host_path`: WD locked = container fails, nothing on the plain disk. Logs and YaCy's query log (`DATA/LOG`) on tmpfs; Docker logging `none` (YaCy logs every query) |
| Start | no restart policy; `web-vpn-yacy-start.service` (`WantedBy=srv-bulk.mount`) starts it once the WD is mounted and gluetun runs; netns watch also restarts it after a gluetun restart |
| Admin | user `admin`, password `secrets/yacy.env` (`YACY_ADMIN_PASSWORD=`, 48 hex, 600), hash written by `yacy/setup.sh`; no host port. Log: `sudo docker exec web-vpn-yacy tail -f /opt/yacy_search_server/DATA/LOG/yacy00.log` |
| Crawl policy | per seed: stays under the seed's path, depth and page limit from `yacy/seeds.txt`, robots.txt always, `noindex`/`nofollow` obeyed, no `?` URLs, no media; agent `yacybot` (cautious); at most 60 pages/min overall, 2 per host in the queue, per-host pause 2 × the server's latency; pages older than 30 days reloaded |
| Crawl start | `web-fetch yacy-crawl` (`web-vpn-yacy-crawl.service`; monthly `web-vpn-yacy-crawl.timer`, enable once the tunnel has its key). Refuses while the tunnel has no working exit (paused or down) |
| Seeds | `yacy/seeds.txt`: `URL [depth 0–5] [max pages]`, `#` comments. Add a line, copy (Deploy), then ai-server: `sudo systemctl start web-vpn-yacy-crawl.service` |
| At start | 3 DNS lookups through the tunnel resolver (`yacy.net`, `roar.eprints.org`, `www.openarchives.org`: built-in OAI source list), no connection; never a peer contact |

## Checks and alerts
| What | Where |
|---|---|
| Container health | gluetun built-in; SearXNG, web-fetch and YaCy also need `eth0` in their netns (old netns after a gluetun restart = unhealthy) |
| netns watch | ai-server `web-vpn-netns-watch.timer` (30 s, `web-fetch netns-watch`, also YaCy): gluetun healthy and a container in an old netns → `docker restart` it, max 2 per 10 min, then gives up (alert below) |
| Status pull | fastpi `ai-stats` (fastpi repo `Docker/grafana/ai-stats`) reads `/status` through the TLS proxy `<port>` (client cert) every 15 s → `ai_webvpn_*` (YaCy: `ai_webvpn_yacy_{up,docs,crawl_queue,crawl_paused}`); exit IP compared with the home IP; fastpi smoke test needs YaCy up once it is reported |
| Alerts | `AiWebVpnExitIsHome` (critical), `AiWebVpnDown` (warning, 15 min, only while ai-server is up and not paused), `AiWebVpnPaused` (weekly line): fastpi repo `Docker/grafana/prometheus/rules/ai-stats.yml` |

Paused = no `secrets/wireguard_private_key` on fastpi: a known state, not an outage.

## Key
Needs its own WireGuard config from the VPN provider: **never mouse's key**. One key used from two places knocks the other tunnel (tested 2026-12-14: mouse's forwarded port changed 40 s after this tunnel came up; port-updater repaired it).

1. VPN provider account: a new WireGuard configuration just for this tunnel (no port forwarding needed); copy only its `PrivateKey`. Server stays `VPN_SERVER_HOSTNAMES` (never mouse's `<server-1>`).
2. fastpi: `install -m 600 /dev/stdin Docker/Web-VPN/secrets/wireguard_private_key` (paste the key, Ctrl-D), then deploy and start (below).

## Deploy
| Step | Command |
|---|---|
| Secrets (fastpi, first time) | `secrets/web-fetch.env` (`API_KEY=` 64 hex, same value as `EXTERNAL_WEB_SEARCH_API_KEY` and `EXTERNAL_WEB_LOADER_API_KEY` in `Open-WebUI/secrets/open-webui.env`), `secrets/searxng.env` (`SEARXNG_SECRET=` 64 hex), `secrets/yacy.env` (`YACY_ADMIN_PASSWORD=` 48 hex), mode 600 |
| Copy (fastpi, `~/HomeLab-AI-Server`) | `rsync -a --exclude target Docker/Web-VPN ai@ai-server:HomeLab-AI-Server/Docker/` |
| Build web-fetch (ai-server, `~/HomeLab-AI-Server/Docker/Web-VPN`) | `sudo docker build --network host -t web-fetch:1.0.0 web-fetch` (the host firewall gives containers no egress; the build fetches crates) |
| YaCy data (ai-server, same folder; once and after a `yacy/settings.conf` change) | `sudo docker stop web-vpn-yacy; sudo bash yacy/setup.sh`; units: `sudo install -m 0644 systemd/web-vpn-yacy-* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable web-vpn-yacy-start.service`; after the key also `sudo systemctl enable --now web-vpn-yacy-crawl.timer` |
| Start (ai-server, same folder) | `sudo docker compose up -d` |
| netns watch (ai-server, once and after a web-fetch change) | `id=$(sudo docker create web-fetch:1.0.0) && sudo docker cp $id:/web-fetch /tmp/web-fetch && sudo docker rm $id && sudo install -m 0755 /tmp/web-fetch /usr/local/bin/web-fetch && sudo rm /tmp/web-fetch && sudo install -m 0644 systemd/web-vpn-netns-watch.* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now web-vpn-netns-watch.timer` |
| Stop (pause) | `sudo docker compose stop` |
| Look | `curl -s 127.0.0.1:<port>/status` (incl. `yacy`), `sudo docker exec web-vpn-gluetun iptables -L INPUT -n -v`, `journalctl -u web-vpn-netns-watch -n 20` |
| Tests | `docker build` runs them (stage `test`); on a dev box `cargo test` in `web-fetch/`; `bash yacy/test_setup.sh` |

## Tested 2026-12-14
| Check | Result |
|---|---|
| Exit IP | the VPN provider's, not the home IP |
| DNS | containers use `127.0.0.1` (gluetun); capture on `eno2` while up: 874 packets, all to the VPN endpoint, no DNS, nothing else |
| Tunnel without handshake | search and load return nothing; `eno2`: only 91 handshake packets to the endpoint |
| Allow-list | Open WebUI → `:8088` works; host, llama-server, `<port>`, `:8000`, `:53` dropped; status via `<port>` works |
| Refusals | of 12 URLs only `example.org` loaded: LAN, loopback, `169.254.169.254`, `localhost`, `llama-server`, `localtest.me` / `10.0.0.1.nip.io` (public names → private address), `file:`, `[::1]` refused |
| Search | 3 results with page text in 1.4 s (throwaway netns without VPN, test query only: the shared-key tunnel had been stopped) |
| netns watch | restarts a container outside gluetun's netns, gives up after 2 restarts in 10 min |

## YaCy tested 2026-12-14
Tunnel with a throwaway key (no handshake), so nothing could really leave.

| Check | Result |
|---|---|
| Robinson | `yacy.conf` after YaCy's own rewrite: `privatepeer`, distribute/receive off, DHT off, no bootstrap or update URLs; no peer ping, no connection attempt in the netns (SYN capture) |
| Fail closed | `yacy-crawl` refused ("no working exit"); a crawl forced through the admin API: on `eno2` only WireGuard packets to the endpoint |
| Search | a pushed test document came back in SearXNG's JSON from engine `yacy` (score 0.8) while DuckDuckGo, Brave, Qwant failed closed; document deleted after |
| Status | `/status` → `"yacy":{"up":true,"docs":…,"crawl_queue":…,"crawl_paused":…}` (digest auth works) |
| Reach | host, Open WebUI → `172.30.10.20:8090` blocked (YaCy also binds `127.0.0.1`); YaCy → llama-server, fastpi: blocked |
| WD locked | bind source missing → container not created, no directory made |
| Read-only | runs with read-only root, data only in `/srv/bulk/yacy`, logs in RAM |
