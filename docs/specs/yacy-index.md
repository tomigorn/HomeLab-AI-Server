# Own search index (YaCy, Robinson mode)

## Goal
Our own private search index for niche results (Swiss law, tax and government; homelab and AI docs). YaCy as a private Robinson peer: never shares index or queries with other peers. Crawls only through the Web-VPN tunnel, index on the encrypted WD, queried by our SearXNG as an extra engine. Owner approved 2026-12-14.

## What it does (2026-12-14)
- `web-vpn-yacy` in gluetun's netns ([Web-VPN README](../../Docker/Web-VPN/README.md), section YaCy): pinned image 1.942, read-only root, uid 100, heap 8 GB, `127.0.0.1:<port>` only.
- Robinson private peer: `cluster.mode=privatepeer`, index distribution/receive off, own network unit without DHT, bootstrap seed lists or update servers; no UPnP, heuristics, auto crawl.
- Data `/srv/bulk/yacy` (LUKS WD); WD locked = container fails (bind without `create_host_path`); started by `web-vpn-yacy-start.service` after the mount. Query log and logs in RAM, Docker logging off.
- Crawls from `Docker/Web-VPN/yacy/seeds.txt` via `web-fetch yacy-crawl` (monthly timer): stays under the seed path, robots.txt, 60 pages/min, 2 per host, 30-day recrawl; refuses while the tunnel has no working exit.
- SearXNG engine `yacy` (`search_mode: local`, weight 0.8). Status `/status` → `yacy` → fastpi `ai-stats` `ai_webvpn_yacy_*`, smoke test.
- **Crawling since 2026-12-14** (own key; monthly timer on). `50_localcrawl_loadprereq=40`: YaCy's default 8 paused the crawler under llama.cpp's load (~17).

## Done-list
| # | Item | Verified by | State |
|---|---|---|---|
| 1 | YaCy in gluetun's netns, pinned, read-only, memory/CPU limits, data on `/srv/bulk/yacy`, never the plain disk | compose up; missing bind source → not created, no dir made | ✅ |
| 2 | Robinson: no DHT, no remote search, no index distribution, no seed upload, random peer name; admin password from `secrets/yacy.env`, no host port, localhost no admin | `yacy.conf` after YaCy's rewrite; netns SYN capture: no peer contact; `test_setup.sh` | ✅ |
| 3 | Crawl only through the tunnel, polite policy, seeds file, recrawl | forced crawl with a dead tunnel: `eno2` only WireGuard; `yacy-crawl` refuses while paused; unit tests for the crawl form | ✅ first real crawl 2026-12-14: 13 seeds, robots.txt, ~60 pages/min, `eno2` only the endpoint |
| 4 | Only SearXNG/web-fetch reach YaCy | host, Open WebUI → `<port>` blocked; YaCy → LAN blocked | ✅ |
| 5 | SearXNG `yacy` engine, JSON results include it | pushed test doc found via SearXNG JSON (engine `yacy`), deleted after | ✅ |
| 6 | Monitoring: `/status` YaCy fields, ai-stats metrics, smoke entry | unit tests (web-fetch, ai-stats); live `/status` | ✅ code; live pull via TLS proxy blocked by post-rules (see Limits) |
| 7 | Docs: Web-VPN README, data classes, roadmap, wiki privacy line | read | ✅ |

## Decisions
- 2026-12-14: Robinson `privatepeer` plus an own network unit: `privatepeer` alone still loads the freeworld seed lists at start.
- 2026-12-14: Docker logging `none` for YaCy: it logs every search query (the user's message) to stdout; its own log stays on tmpfs.
- 2026-12-14: crawl starts and status through web-fetch (Rust, HTTP digest) instead of shell: web-fetch already runs in the netns and serves `/status`.
- 2026-12-14: web-fetch image builds with `--network host`: the host firewall gives containers no egress.

## Limits
- At start YaCy resolves `yacy.net`, `roar.eprints.org`, `www.openarchives.org` (through the tunnel resolver), no connection.
- `fedlex.admin.ch` renders with JavaScript: YaCy may index little of it.
- fastpi `ai-stats` reads `/status` through the TLS proxy (`172.30.10.30`), but `gluetun/post-rules.txt` still only lets `172.30.10.1` reach `:8089` (from the TLS proxy change): status shows down until that rule is updated.
