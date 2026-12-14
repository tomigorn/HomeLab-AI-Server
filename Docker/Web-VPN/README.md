# Web-VPN
Web search for every model (main, uncensored, future ones), plus our own private search index (YaCy). Every request it causes (search, page, DNS, crawl) leaves the house only through a WireGuard tunnel to the VPN provider (gluetun). No tunnel, no web: search fails instead of going direct.

**State: live 2026-12-14 (own key)**, VPN exit. Web results from Yahoo (Bing's index) and Mwmbl, plus our YaCy index; most other engines refuse this exit (section Search engines).

## How it works
| Part | What |
|---|---|
| `gluetun` (`web-vpn-gluetun`, `172.30.10.20`) | tunnel, kill switch, DNS (`127.0.0.1:53`, upstream through the tunnel); server `VPN_SERVER_HOSTNAMES` in `.env`. Host firewall: out only udp/51820 (README Network and firewall) |
| `searxng` (`web-vpn-searxng`) | metasearch, in gluetun's netns, listens on `127.0.0.1:<port>` only; no query logging, no limiter, JSON on. Engines: Yahoo (weight 1.8), Mwmbl, Mojeek, DuckDuckGo, Qwant, our YaCy (`search_mode: local`, weight 0.3); `keep_only` in `searxng/settings.yml`, `safe_search: 0` (uncensored; web-fetch sends only `q` and `format`). Section Search engines |
| `yacy` (`web-vpn-yacy`) | own search index, private Robinson peer (no P2P), in gluetun's netns, listens on `127.0.0.1:<port>` only; data on the encrypted WD `/srv/bulk/yacy`. Section YaCy |
| `web-fetch` (`web-vpn-fetch`, Rust, `web-fetch/`) | in gluetun's netns. `:8088` API for Open WebUI (bearer key): `POST /search` asks SearXNG for up to 2× the wanted results, loads their pages and drops those that came back with ≤ 300 characters (snippet only; kept only if no page has text), `POST /load` loads given URLs. `:8089` `GET /status` (tunnel, exit IP, `exit_check`, SearXNG, YaCy: up, documents, crawl queue, paused), published as host `<port>` |
| Open WebUI | `WEB_SEARCH_ENGINE=external` → web-fetch `/search`, page text comes back as the result (`BYPASS_WEB_SEARCH_WEB_LOADER`), so Open WebUI never resolves or opens a result URL itself. URLs pasted into a chat: `WEB_LOADER_ENGINE=external` → `/load` |

web-fetch refuses everything but http/https, URLs with credentials, local names (no dot, `.lan`, `.local`, `.homelab`, …) and any target that is not a public address, checked on every DNS answer (through the tunnel resolver) and on every redirect (max 5). Limits per page: 12 s, 2 MiB, 6000 characters of text; at most 5 results, 20 URLs per call. It logs counts only, never queries or URLs. Results without a public host (an engine's redirect path such as `http:///go/v1/…`) are dropped before anything is loaded.

### Search engines (2026-12-14)
Checked from the VPN exit with 5–6 real queries each. No engine with an account or API key (would tie queries to the owner); no Yandex (owner decides).

| Engine | Index | From this exit | In |
|---|---|---|---|
| Yahoo | Bing's | answers, relevant; best of the three → weight 1.8 | ✅ |
| Mwmbl | own (open) | answers, mostly relevant, some noise | ✅ |
| YaCy | ours (13 seeds) | answers, matches single words → weight 0.3 | ✅ |
| Mojeek | own (UK) | answered 2 queries, then `403` | ⚠️ kept, mostly suspended (403 from the VPN exit) |
| DuckDuckGo | Bing's + own | `403` on its search form | ✅ (in case it lifts) |
| Qwant | Bing's + own | `403` bot wall | ✅ (in case it lifts) |
| Startpage | Google's | bot wall (Anubis) → parse error on 5 of 5 | ❌ |
| Google | own | `403` (access denied) on 5 of 5 | ❌ |
| Bing (direct) | own | answers with unrelated pages (deepl.com, swiss.com for tax or stock questions), any language | ❌ |
| Brave web | own | only cloaked click URLs (`/go/v1/…`, target known only to Brave; [searxng#6967](https://github.com/searxng/searxng/issues/6967), inactive upstream) | ❌ |
| PrivacyWall, Yep, CrowdView | — | `429`, HTTP error, empty | ❌ |
| Wiby | own (small web) | unrelated | ❌ |

A refused engine is suspended 180 s (SearXNG default), then asked again.

### Who may reach what (`gluetun/post-rules.txt`)
| From | To | |
|---|---|---|
| Open WebUI `172.30.10.11` | `:8088` web-fetch | allowed |
| host via published `127.0.0.1:<port>`, fastpi via the TLS proxy `<port>` | `:8089` status | allowed |
| anything else on network `ai` | any port of `172.30.10.20` (incl. DNS, control server, SearXNG) | dropped |
| web-fetch (uid 65060), SearXNG (uid 977), YaCy (uid 100) | anything over `eth0` (LAN, other containers) | rejected: they only reach the tunnel and `127.0.0.1` |
| SearXNG (search), web-fetch (status, crawl start) | YaCy `127.0.0.1:<port>` | allowed, inside the netns only; admin pages need the password (`secrets/yacy.env`, HTTP digest), localhost alone is no admin |

Every model searches (owner 2026-12-14): capability `web_search` true and `builtin_tools` false on both models and in `models.default_metadata` (new models inherit it), `function_calling` legacy in the models and in `models.default_params`. Open WebUI's native `fetch_url` tool would open URLs from the home IP; native mode with `builtin_tools` false injects no tool at all, and the search handler only runs in legacy mode, so a switch in chat controls means no search, never a direct fetch.

## Kill switch (side by side with mouse)
| Layer | mouse (fastpi) | Web-VPN (ai-server) |
|---|---|---|
| Firewall | gluetun: out only through the tunnel | same, plus host firewall: out only udp/51820 |
| Tunnel down | gluetun unhealthy; clients share its netns (no network); netns watch | same (`web-vpn-netns-watch.timer`) |
| Exit IP check | no live check: only the post-update check `mouse.vpn-egress` (qBittorrent IP ≠ home) | `web-vpn-exit-watch.timer` (30 s, `web-fetch exit-watch`): gluetun's public IP must be known, organization in `VPN_EXIT_ORGS` and ≠ home IP (`HOME_IP`, else the home DDNS name `HOME_IP_HOST` from `secrets/home-ip.env`, last value kept; neither set = exit refused) → else `docker stop` SearXNG, web-fetch, YaCy; started again only once the check passes (state `/var/lib/web-vpn-exit-watch/state.json`) |
| In the app | — | web-fetch: same check before `/search` and `/load` (pass trusted 60 s, refusal rechecked per request) → `503 {"error":"VPN exit check failed"}`; `yacy-crawl` refuses too; `/status` shows `exit_check` |
| Alert | `PortUpdaterReattachLoop`, netns watch Telegram | `AiWebVpnExitIsHome` (critical); stopped by the watch → `AiWebVpnDown` (status gone, 15 min) |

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
| Crawl start | `web-fetch yacy-crawl` (`web-vpn-yacy-crawl.service`; monthly `web-vpn-yacy-crawl.timer`, enabled 2026-12-14). Refuses while the tunnel has no working exit or the exit check fails |
| Load | `50_localcrawl_loadprereq=40`: YaCy's default 8 paused the crawler while llama.cpp keeps the load at ~17 |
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
| YaCy data (ai-server, same folder; once and after a `yacy/settings.conf` change) | `sudo docker stop web-vpn-yacy; sudo bash yacy/setup.sh`; units: `sudo install -m 0644 systemd/web-vpn-yacy-* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable web-vpn-yacy-start.service`; `sudo systemctl enable --now web-vpn-yacy-crawl.timer` |
| Start (ai-server, same folder) | `sudo docker compose up -d` |
| netns and exit watch (ai-server, once and after a web-fetch change) | `id=$(sudo docker create web-fetch:1.0.0) && sudo docker cp $id:/web-fetch /tmp/web-fetch && sudo docker rm $id && sudo install -m 0755 /tmp/web-fetch /usr/local/bin/web-fetch && sudo rm /tmp/web-fetch && sudo install -m 0644 systemd/web-vpn-netns-watch.* systemd/web-vpn-exit-watch.* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now web-vpn-netns-watch.timer web-vpn-exit-watch.timer` |
| Stop (pause) | `sudo docker compose stop` |
| Look | `curl -s 127.0.0.1:<port>/status` (incl. `yacy`), `sudo docker exec web-vpn-gluetun iptables -L INPUT -n -v`, `journalctl -u web-vpn-netns-watch -u web-vpn-exit-watch -n 20` |
| Tests | `docker build` runs them (stage `test`); on a dev box `cargo test` in `web-fetch/`; `bash yacy/test_setup.sh` |

## Live 2026-12-14 (own key)
| Check | Result |
|---|---|
| Broken links | root cause: Brave web's cloaked `/go/v1/…` URLs (SearXNG made them `http:///go/v1/…`); Brave removed, web-fetch drops host-less links (test) |
| Engines (SearXNG, 6 queries: stocks, Bern weather, Swiss VAT, llama.cpp, Gotthard news, MDMA harm reduction) | each query 2–3 of Yahoo, Mwmbl, YaCy (verifier 2026-12-14: Mwmbl or Yahoo missing on some, ranking Mwmbl-heavy, some pages only a 154-character snippet); e.g. VAT → `estv.admin.ch/en/vat-rates-switzerland`, harm reduction → `thresholdsafe.com`, `knowyouroptions.me` (safe search off) |
| Result quality (2026-12-14 later, 5 queries from Open WebUI: CH price, software version, news, Swiss topic, how-to; 5 results asked) | before: 19 of 25 results with ≥ 1000 characters of text (6 shorter or empty); after Yahoo weight 1.8 and snippet-only dropped: 21 of 21 (python version and how-to return 3 instead of 5, the rest 5). Yahoo in the top 5 of SearXNG: 9 → 16 of 25 slots, Mwmbl 8 → 5. Exit check `ok` after |
| Exit gate tests | `/search` and `/load` answer `503 VPN exit check failed` (unit tests in `main.rs`, proven by removing the gate: both fail with 502) |
| Search from Open WebUI (general) | stocks → `investorplace.com`, `optionspilot.app`, `finance.yahoo.com` (6002 chars each); VAT → `estv.admin.ch` 2525, `klearconseils.ch` 3884, `vatcalc.com` 154; Gotthard → `gotthardtunnel.ch` 3746 |
| Search from Open WebUI (YaCy only, before the engine change) | `Mehrwertsteuer Schweiz` → 3 `https://www.ch.ch/…` pages, 4063–6002 chars; `docker compose healthcheck` → 3 `https://docs.docker.com/…`, 1884–3791 chars; `WireGuard configuration` → `wiki.archlinux.org`, `docs.openwebui.com`, 6002 chars each; 1.5 s |
| Leak capture `eno2` (searches, crawl, kill-switch test, 15 min) | outside the LAN only the VPN server's WireGuard endpoint (+ host NTP to Canonical); DNS only the host's own the home DDNS name lookup (exit watch), no search or crawl name; no IPv6 |
| Tunnel down (`docker stop web-vpn-gluetun`) | Open WebUI search: timeout; exit watch stopped SearXNG, web-fetch, YaCy (`ExitUnknown`); gluetun back → healthy in 40 s, the watch started all three |
| Exit faked | `HOME_IP` = exit → `/search` `503`, `/status` `exit_check: ExitIsHome`, `yacy-crawl` refused; `VPN_EXIT_ORGS` other → watch stopped all three (`NotVpnProvider`), Open WebUI → connection refused; real check → started again |
| YaCy first crawl | 13 of 13 seeds started; robots.txt read per host; ~60 pages/min; 189 documents after 6 min |
| Monitoring (fastpi) | `ai_webvpn_status_up 1`, `exit_is_home 0`, no Web-VPN alert; smoke entry `up` |

## Tested 2026-12-14 (before the own key)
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
