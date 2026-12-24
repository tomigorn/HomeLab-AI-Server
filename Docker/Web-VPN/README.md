# Web-VPN
Web search for every model (main, uncensored, future ones), plus our own private search index (YaCy). Every request it causes (search, page, DNS, crawl) leaves the house only through a WireGuard tunnel to the VPN provider (gluetun). No tunnel, no web: search fails instead of going direct.

**State: live 2026-12-14 (own key)**. Provider, servers, exit IPs and the topic lists are private (section Private values). Web results from Yahoo (Bing's index) and Mwmbl, plus our YaCy index; Yandex only in profile `dmca`; most other engines refuse this exit (section Search engines).

The model searches by itself when a question needs current or exact facts (Open WebUI tool `web_search`, `Open-WebUI/functions/web_search.py`, spec `docs/specs/web-search-on-demand.md`); every search shows as `🔎 searched (<profile>): "<query>"` above the answer.

## How it works
| Part | What |
|---|---|
| `gluetun` (`web-vpn-gluetun`, `172.30.10.20`) | tunnel, kill switch, DNS (`127.0.0.1:53`, upstream through the tunnel); provider, country and servers from `.env`. Host firewall: out only the WireGuard port (README Network and firewall) |
| `searxng` (`web-vpn-searxng`) | metasearch, in gluetun's netns, listens on `127.0.0.1:<port>` only; no query logging, no limiter, JSON on. Engines and profiles in `engines.toml` (section Search engines); `searxng/settings.yml` is generated from it plus `searxng/base.yml` (`web-vpn-engine render`), `safe_search: 0` (uncensored) |
| `yacy` (`web-vpn-yacy`) | own search index, private Robinson peer (no P2P), in gluetun's netns, listens on `127.0.0.1:<port>` only; data on the encrypted WD `/srv/bulk/yacy`. Section YaCy |
| `web-fetch` (`web-vpn-fetch`, Rust, `web-fetch/`) | in gluetun's netns. `:8088` API for Open WebUI (bearer key): `POST /search` (section Query rules) asks SearXNG for the profile's engines only, up to 2× the wanted results, loads their pages and drops those that came back with ≤ 300 characters (snippet only; kept only if no page has text), `POST /load` loads given URLs (a URL holding private data or free text in path/query is dropped; with `allowed`/`turn` from the `read_link` tool only links of the user's messages or of that answer's `/search` results, else `403`; all dropped → `400`/`403`), `POST /scrub` applies the query rules to any texts (`{"texts": […]}` → `{"texts", "removed"}`, nothing leaves, no exit check; Open WebUI filter "Privacy for tools"). `:8089` `GET /status` (tunnel, exit IP, `exit_check`, SearXNG, YaCy: up, documents, crawl queue, paused), published as host `<port>`. Host side also `web-vpn-engine` (section Add a search engine) |
| `web-fetch` `POST /pictures` (1.6.0) | `{"query","count"}` → up to 8 real photos of a named thing as base64 with their page: hits of the image engines (profile `pictures`: Flickr, Openverse, Unsplash, Bing Images, Wikimedia Commons; their family filter on), taking turns with the preview pictures (og, twitter) and photos with a matching alt text of the first 8 pages of a `standard` search (makers' own pages). Same privacy filter, exit check and address guards as `/search`; JPEG, PNG, WebP by content, 12 KB to 6 MB each |
| `web-fetch` `POST /law` (1.7.0) | `{"place","law","articles","words"}` → articles of Swiss law, word for word, read live: LexFind finds the law (federal, 26 cantons, 14 municipalities), text from Fedlex, the canton's LexWork system or its PDF; city of Zurich from its own collection. Same privacy filter, exit check and address guard; nothing is stored |
| Open WebUI | tool `read_link(url)` → `/load`; filter `tool_privacy` → `/scrub` for every outgoing tool argument; tool `web_search(query, profile)` → web-fetch `/search` only (`172.30.10.20:8088`, key `EXTERNAL_WEB_SEARCH_API_KEY`), page text comes back as the result, so Open WebUI never resolves or opens a result URL itself. URLs pasted into a chat: `WEB_LOADER_ENGINE=external` → `/load` |

web-fetch refuses everything but http/https, URLs with credentials, local names (no dot, `.lan`, `.local`, `.homelab`, …) and any target that is not a public address, checked on every DNS answer (through the tunnel resolver) and on every redirect (max 5). Limits per page: 12 s, 2 MiB, 6000 characters of text; at most 5 results, 20 URLs per call. It logs counts only, never queries or URLs. Results without a public host (an engine's redirect path such as `http:///go/v1/…`) are dropped before anything is loaded.

### Search engines and profiles
One file: `engines.toml`. A profile is a set of engines the model picks per search; web-fetch reads the file on every search, SearXNG's `settings.yml` is rendered from it. No engine with an account or API key (would tie queries to the owner).

| Profile | Engines | For |
|---|---|---|
| `standard` (default) | Yahoo (weight 1.8), Mwmbl, YaCy (weight 0.3) | everything, incl. political or other sensitive topics, drugs, health |
| `dmca` (restricted) | Yandex, YaCy | only content Western engines remove for copyright (films, music, books, software) |

Checked from the VPN exit (2026-12-14, 3–6 real queries each):

| Engine | Index | From this exit | In |
|---|---|---|---|
| Yahoo | Bing's | answers, relevant; best of the three → weight 1.8 | `standard` |
| Mwmbl | own (open) | answers, mostly relevant, some noise | `standard` |
| YaCy | ours | answers, matches single words → weight 0.3 | both |
| Mojeek | own (UK) | answered 2 queries, then `403`, later `access denied` | ❌ (removed 2026-12-16 with `web-vpn-engine remove mojeek --profile standard`) |
| Yandex | own (RU) | 4 of 4 answered, relevant (kernel.org, docs.python.org, meteoswiss, ubuntu mirrors); censored on political topics by its home country's law | `dmca` only |
| DuckDuckGo, Qwant | Bing's + own | `403` bot wall | ❌ (removed 2026-12-14; `add` tests them again) |
| Startpage | Google's | bot wall (Anubis) → parse error on 5 of 5 | ❌ |
| Google | own | `403` (access denied) on 5 of 5 | ❌ |
| Bing (direct) | own | answers with unrelated pages (deepl.com, swiss.com for tax or stock questions), any language | ❌ |
| Brave web | own | only cloaked click URLs (`/go/v1/…`, target known only to Brave; [searxng#6967](https://github.com/searxng/searxng/issues/6967), inactive upstream) | ❌ |
| PrivacyWall, Yep, CrowdView | — | `429`, HTTP error, empty | ❌ |
| Wiby | own (small web) | unrelated | ❌ |
| Marginalia | own | needs an API key | ❌ (refused by `add`) |

A refused engine is suspended 180 s (SearXNG default), then asked again.

### Query rules (web-fetch, unit-tested)
| Rule | What |
|---|---|
| Private data | mail addresses, phone numbers, IP addresses, keys and tokens, IBANs (with or without spaces, mod-97 checked) and street addresses (`Bahnhofstrasse 12`, `Obere Gasse 5`, `221b Baker Street`, `Rue du Rhône 12`, with a following `8001 Zürich`) are cut from every query before it leaves; a query of only private data → `400`. A URL counts as private when its host is an IP address, it carries credentials, or a path or query part is a mail, key, phone number or IBAN. Kept: street words without a house number (`Wall Street`, `Route 66`, `Abbey Road 1969`) |
| Measured values | cut for every model: blood pressure pairs (`152/97`, 60–300 / 30–200), any number with a lab or pulse unit (`mg/dl`, `mmol/l`, `ng/ml`, `mmHg`, `bpm`, …), a number after a lab term (`HbA1c`, `glucose`, `blood sugar`, `LDL`, `TSH`, `BMI`, `pulse`, `blood pressure`, `HbA1c-Wert`, …, with or without `%`), also after up to 3 link words (`is`, `was`, `of`, `=`, `:`, `ist`, `war`, `von`, `level`, `now`, …: `HbA1c is 6.9`, `glucose level is now 140`) or joined (`HbA1c=6.9`), a link-word gap never takes a year; a bare 30–300 after `weight`/`height`/`Gewicht` (same gaps), `kg`/`lb`/`cm` values only when the query has a body word (`weight`, `height`, `BMI`, `Gewicht`, …), full dates (`12.03.1980`, `1980-03-12`, `5 May 2026`, `March 12, 1980`), a year after `born`/`geboren`/`DOB`, ages (`43 years old`, `43-year-old`, `aged 43`, `Alter 43`, `43yo`). Kept: version numbers (`1.1.1`, `v2.5`, `570.86.16`), a bare year (`2026 news`), product numbers (`RTX 5090`), prices, `24/7`, `kg` or `cm` without a body word, a number after any other word (`HbA1c test takes 2 hours`, `weight of 3 boxes`). The answer's `removed` counts them with the rest; the `🔎` line shows the cut query and `(removed: N)` |
| Profile | unknown or missing → `standard`; a restricted profile (`restricted = true`, always `dmca`) with a term of a political or other sensitive topic → `standard` (lists private, section Search topics; not loaded → every restricted-profile query → `standard`) |
| Engines | SearXNG is asked for the profile's engines only (`engines=`), `safesearch=0` |
| Answer | with `profile` in the request: `{"profile","query","removed","results"}` (profile and query as really used); without it the plain list (Open WebUI's external search format) |
| Limits | query cut to 200 characters (`/scrub`: no cut); the tool allows 3 searches per answer |
| Same rules everywhere | `/search` (query), `/load` (each URL) and `/scrub` (any tool argument, Open WebUI filter `tool_privacy`) use the one rule set in `query.rs` |

### Add a search engine
Owner manual. Every step: where, command, what you should see. Tab completion: `web-vpn-engine <Tab>`.

**1. Find the engine's name**

`ai-server (ssh ai-server-direct), ~/HomeLab-AI-Server/Docker/Web-VPN:`
```sh
sudo web-vpn-engine available
```
Expected: one SearXNG engine name per line (`1337x`, `bing`, `mojeek`, `seznam`, `yandex`, …). Descriptions: [SearXNG engine list](https://docs.searxng.org/user/configured_engines.html). Engines that need an account or API key (`marginalia`, `braveapi`, `google cse`, …) are refused in step 3.

**2. Pick the profile**

| Profile | When |
|---|---|
| `standard` | normal web search: everything, incl. political or other sensitive topics, health |
| `dmca` | only for things Western engines remove for copyright (films, music, books, software); never gets queries on sensitive topics |
| a new name, e.g. `news` | creates a new profile (step 7) |

**3. Add it (it tests first, from the VPN exit)**

`ai-server (ssh ai-server-direct), ~/HomeLab-AI-Server/Docker/Web-VPN:`
```sh
sudo web-vpn-engine add <engine> --profile <profile>
```
Expected, accepted (real run 2026-12-14):
```
Testing seznam from the VPN exit (3 queries), temporary SearXNG...
  1. "linux kernel release": 10 results, first: The Linux Kernel Archives - Releases (www.kernel.org)
  2. "python documentation": 7 results, first: Welcome to Python.org (www.python.org)
  3. "swiss weather forecast": 7 results, first: Homepage - MeteoSwiss (www.meteoswiss.admin.ch)
Added seznam to profile test (3 of 3 answered, 3 relevant). SearXNG restarted; live: 10 results, first: The Linux Kernel Archives - Releases (www.kernel.org)
```
Expected, blocked from the VPN exit (nothing changed):
```
Testing google from the VPN exit (3 queries), temporary SearXNG...
  1. "linux kernel release": refused: access denied
  2. "python documentation": refused: Suspended: access denied
  3. "swiss weather forecast": refused: Suspended: access denied
refused google: blocked from the VPN exit (access denied); nothing changed
```
Expected, needs an account (nothing changed):
```
refused marginalia: SearXNG marks it as needing an API key (would tie every query to an account)
```
Other refusals: `no results from the VPN exit` (e.g. `wikipedia`), `answered 3 of 3, but fewer than 2 with relevant results`, `not a SearXNG engine name`, `VPN exit check` failed. Own test queries: add `--query "<q1>" --query "<q2>" --query "<q3>"`.

**4. Check it live**

`ai-server (ssh ai-server-direct), ~/HomeLab-AI-Server/Docker/Web-VPN:`
```sh
sudo web-vpn-engine list
```
Expected: the engine under its profile with `answers (<n> results)`:
```
standard
  yahoo        answers (7 results)
  mwmbl        answers (58 results)
  yacy         answers (7 results)
dmca (restricted: sensitive queries go to standard)
  yandex       answers (10 results)
  yacy         answers (7 results)
```
Then in the chat (https://ai.holy-grail.ch, new chat): for `standard` ask "What is the latest stable version of the Linux kernel right now?"; above the answer it shows `🔎 searched (standard): "latest stable Linux kernel version"` and the sources. For `dmca` ask for a download (e.g. an old software installer): `🔎 searched (dmca): "…"`.

**5. Copy into the repo (keeps it after the next deploy)**

`fastpi, ~/HomeLab-AI-Server:`
```sh
rsync -a ai-server-direct:HomeLab-AI-Server/Docker/Web-VPN/engines.toml Docker/Web-VPN/ && rsync -a ai-server-direct:HomeLab-AI-Server/Docker/Web-VPN/searxng/settings.yml Docker/Web-VPN/searxng/
git add Docker/Web-VPN/engines.toml Docker/Web-VPN/searxng/settings.yml && git commit -m 'Web-VPN: add <engine> to <profile>'
```

**6. Remove it, or move it to another profile**

`ai-server (ssh ai-server-direct), ~/HomeLab-AI-Server/Docker/Web-VPN:`
```sh
sudo web-vpn-engine remove <engine>                      # from every profile
sudo web-vpn-engine remove <engine> --profile <profile>  # from one profile; then add it to the other (step 3)
```
Expected (real run): `Removed seznam from every profile. SearXNG restarted.` A profile left without engines disappears; the last engine of `standard` cannot be removed. Then step 5.

**7. If it breaks (search fails, `list` shows nothing)**

`ai-server (ssh ai-server-direct), ~/HomeLab-AI-Server/Docker/Web-VPN:` every `add`/`remove` saves the previous file as `engines.toml.bak`:
```sh
sudo cp engines.toml.bak engines.toml && sudo web-vpn-engine render
```
Expected: `searxng/settings.yml rendered from engines.toml, SearXNG restarted.` Still broken: the committed version from fastpi (`fastpi, ~/HomeLab-AI-Server:` `rsync -a Docker/Web-VPN/engines.toml Docker/Web-VPN/searxng ai-server-direct:HomeLab-AI-Server/Docker/Web-VPN/`), then `sudo web-vpn-engine render` on ai-server. Logs: `sudo docker logs --tail 50 web-vpn-searxng`. Tell the admin with the output of `sudo web-vpn-engine list`.

**8. New profile**

`sudo web-vpn-engine add <engine> --profile <new-name>` creates it (lower case, digits, `-`). The model can use it at once (`web_search(query, "<new-name>")`), but only knows when to: add one line about it to the prompt in `Open-WebUI/functions/web_search_guide.py` (owner's text, `fastpi, ~/HomeLab-AI-Server/Docker/Open-WebUI:` then `bash functions/install.sh`). Sensitive-topic protection for a censored engine: `restricted = true` under `[profiles.<name>]` in `engines.toml`, then `sudo web-vpn-engine render`.

How it tests: a temporary SearXNG in gluetun's netns (same image, user, firewall and DNS, so only through the tunnel); an engine already in another profile is tested on the live SearXNG. Accepted = results for at least 2 of 3 queries, at least 2 relevant. Template entry: comment block in `engines.toml`.

### Who may reach what (`gluetun/post-rules.txt`)
| From | To | |
|---|---|---|
| Open WebUI `172.30.10.11` | `:8088` web-fetch | allowed |
| host via published `127.0.0.1:<port>`, fastpi via the TLS proxy `<port>` | `:8089` status | allowed |
| anything else on network `ai` | any port of `172.30.10.20` (incl. DNS, control server, SearXNG) | dropped |
| web-fetch (uid 65060), SearXNG (uid 977), YaCy (uid 100) | anything over `eth0` (LAN, other containers) | rejected: they only reach the tunnel and `127.0.0.1` |
| SearXNG (search), web-fetch (status, crawl start) | YaCy `127.0.0.1:<port>` | allowed, inside the netns only; admin pages need the password (`secrets/yacy.env`, HTTP digest), localhost alone is no admin |

Every model searches on demand (owner 2026-12-14): native function calling with our tools only (`web_search`, since 2026-12-16 also `read_link` → `/load` and the local `everyday`; `toolIds`), capability `builtin_tools` false (no built-in tool, so never Open WebUI's `fetch_url` from the home IP) on every model and in `models.default_metadata` / `models.default_params` (new models inherit it); set by `Open-WebUI/functions/chat_models.py`. Every outgoing tool argument first passes `/scrub` (filter `tool_privacy`). The guide filter (`web_search_guide.py`) adds the owner's instructions (when to search, query and profile rules) whenever the tool is offered; the chat's Web Search switch makes the model search at least once.

## Private values
Owner 2026-12-17: never in git. The repo holds placeholders (`.env.example`) and a sample with invented words.

| What | Where | Mode |
|---|---|---|
| VPN provider, country, servers (`VPN_SERVICE_PROVIDER`, `VPN_SERVER_COUNTRIES`, `VPN_SERVER_HOSTNAMES`), exit organisation (`VPN_EXIT_ORGS`), `SEARCH_TOPICS_DIR` | `.env` on fastpi and ai-server (compose fails without them; the exit watch unit reads it too) | `600` |
| Real topic lists `search-topics.toml` | fastpi `secrets/`; ai-server `/etc/web-vpn/` (bind mount ro) and `secrets/` | `root:65060 0640`, dir `0750` (ai-server `/etc`); else `600` |
| Topic cases `search-topics-cases.toml` | fastpi and ai-server `secrets/` | `600` |
| Home DDNS name, keys | `secrets/*.env`, `secrets/wireguard_private_key` (section Deploy) | `600` |

### Search topics: change them
Logic in `web-fetch/src/query.rs` (`Topics`, `route`); sample `web-fetch/search-topics.example.toml` (`words`: whole words, `stems`: word starts, `phrases`: anywhere; lower case, no list empty). Cases: `[[case]]` with `expect = "standard"` (must leave `dmca`) or `"keep"` and `each = […]`.

Fail-safe: file missing, unreadable, not valid or a list empty → every query to a restricted profile goes to `standard`; logged once at start (`search topics: rules not loaded`, no words). Read at start only.

1. `fastpi, ~/HomeLab-AI-Server/Docker/Web-VPN:` edit `secrets/search-topics.toml`, add a case to `secrets/search-topics-cases.toml`.
2. Same folder: `cd web-fetch && SEARCH_TOPICS=../secrets/search-topics.toml SEARCH_TOPICS_CASES=../secrets/search-topics-cases.toml SEARCH_TOPICS_REQUIRE_PRIVATE=1 cargo test` → all `ok`.
3. `fastpi, ~/HomeLab-AI-Server:` `rsync -a --exclude target Docker/Web-VPN ai@ai-server:HomeLab-AI-Server/Docker/` (no `--delete`; copies `.env` and `secrets/`).
4. `ssh ai-server 'cd ~/HomeLab-AI-Server/Docker/Web-VPN && sudo install -d -m 0750 -o root -g 65060 /etc/web-vpn && sudo install -m 0640 -o root -g 65060 secrets/search-topics.toml /etc/web-vpn/ && sudo docker compose build --no-cache web-fetch && sudo docker compose up -d --force-recreate web-fetch'` → the build runs every test incl. the private cases (build secrets, in no layer); a failing test keeps the old version running.
5. `sudo docker logs web-vpn-fetch 2>&1 | grep -c "rules not loaded"` → `0`.
6. Commit only code and the sample (`secrets/` and `.env` are ignored).

## Kill switch (side by side with mouse)
| Layer | mouse (fastpi) | Web-VPN (ai-server) |
|---|---|---|
| Firewall | gluetun: out only through the tunnel | same, plus host firewall: out only the WireGuard port |
| Tunnel down | gluetun unhealthy; clients share its netns (no network); netns watch | same (`web-vpn-netns-watch.timer`) |
| Exit IP check | no live check: only the post-update check `mouse.vpn-egress` (qBittorrent IP ≠ home) | `web-vpn-exit-watch.timer` (30 s, `web-fetch exit-watch`): gluetun's public IP must be known, organization in `VPN_EXIT_ORGS` (`.env`, private; empty = refused) and ≠ home IP (`HOME_IP`, else the home DDNS name `HOME_IP_HOST` from `secrets/home-ip.env`, last value kept; neither set = exit refused) → else `docker stop` SearXNG, web-fetch, YaCy; started again only once the check passes (state `/var/lib/web-vpn-exit-watch/state.json`) |
| In the app | — | web-fetch: same check before `/search` and `/load` (pass trusted 60 s, refusal rechecked per request) → `503 {"error":"VPN exit check failed"}`; `yacy-crawl` refuses too; `/status` shows `exit_check` |
| Alert | `PortUpdaterReattachLoop`, netns watch Telegram | `AiWebVpnExitIsHome` (critical); stopped by the watch → `AiWebVpnDown` (status gone, 15 min) |

## YaCy (own index)
Our own search index for niche results (Swiss law, tax and government, homelab and AI docs) that the big engines rank low. SearXNG asks it in both profiles (`engines.toml`).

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

1. VPN provider account: a new WireGuard configuration just for this tunnel (no port forwarding needed); copy only its `PrivateKey`. Servers stay `VPN_SERVER_HOSTNAMES` in `.env` (never the server mouse uses).
2. fastpi: `install -m 600 /dev/stdin Docker/Web-VPN/secrets/wireguard_private_key` (paste the key, Ctrl-D), then deploy and start (below).

## Deploy
| Step | Command |
|---|---|
| Secrets (fastpi, first time) | `secrets/web-fetch.env` (`API_KEY=` 64 hex, same value as `EXTERNAL_WEB_SEARCH_API_KEY` and `EXTERNAL_WEB_LOADER_API_KEY` in `Open-WebUI/secrets/open-webui.env`), `secrets/searxng.env` (`SEARXNG_SECRET=` 64 hex), `secrets/yacy.env` (`YACY_ADMIN_PASSWORD=` 48 hex), `secrets/home-ip.env` (`HOME_IP_HOST=` the home DDNS name, for the exit check; private), mode 600; private values and topic files: section Private values |
| Copy (fastpi, `~/HomeLab-AI-Server`) | `rsync -a --exclude target Docker/Web-VPN ai@ai-server:HomeLab-AI-Server/Docker/` |
| Build web-fetch (ai-server, `~/HomeLab-AI-Server/Docker/Web-VPN`) | `sudo docker compose build web-fetch` (host network: the host firewall gives containers no egress; the build fetches crates; the tests incl. the private search-topic cases gate it, section Search topics) |
| YaCy data (ai-server, same folder; once and after a `yacy/settings.conf` change) | `sudo docker stop web-vpn-yacy; sudo bash yacy/setup.sh`; units: `sudo install -m 0644 systemd/web-vpn-yacy-* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable web-vpn-yacy-start.service`; `sudo systemctl enable --now web-vpn-yacy-crawl.timer` |
| Start (ai-server, same folder) | `sudo docker compose up -d` (after a web-fetch or `.env` change `--force-recreate`; after a gluetun recreate run `up -d` again for the search containers); after a `searxng/settings.yml` change also `sudo docker restart web-vpn-searxng` |
| netns and exit watch, `web-vpn-engine` (ai-server, once and after a web-fetch change) | `id=$(sudo docker create web-fetch:1.7.0) && sudo docker cp $id:/web-fetch /tmp/web-fetch && sudo docker rm $id && sudo install -m 0755 /tmp/web-fetch /usr/local/bin/web-fetch && sudo rm /tmp/web-fetch && sudo ln -sf /usr/local/bin/web-fetch /usr/local/bin/web-vpn-engine && sudo install -m 0644 completions/web-vpn-engine.bash /etc/bash_completion.d/web-vpn-engine && sudo install -m 0644 systemd/web-vpn-netns-watch.* systemd/web-vpn-exit-watch.* /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now web-vpn-netns-watch.timer web-vpn-exit-watch.timer` |
| Stop (pause) | `sudo docker compose stop` |
| Look | `curl -s 127.0.0.1:<port>/status` (incl. `yacy`), `sudo docker exec web-vpn-gluetun iptables -L INPUT -n -v`, `journalctl -u web-vpn-netns-watch -u web-vpn-exit-watch -n 20` |
| Tests | the build runs them (stage `test`, private cases required); on a dev box `cargo test` in `web-fetch/` (sample topics), with the private cases: section Search topics step 2; `bash yacy/test_setup.sh` |

## Live 2026-12-14 (own key)
| Check | Result |
|---|---|
| Broken links | root cause: Brave web's cloaked `/go/v1/…` URLs (SearXNG made them `http:///go/v1/…`); Brave removed, web-fetch drops host-less links (test) |
| Engines (SearXNG, 6 queries: stocks, Bern weather, Swiss VAT, llama.cpp, Gotthard news, MDMA harm reduction) | each query 2–3 of Yahoo, Mwmbl, YaCy (verifier 2026-12-14: Mwmbl or Yahoo missing on some, ranking Mwmbl-heavy, some pages only a 154-character snippet); e.g. VAT → `estv.admin.ch/en/vat-rates-switzerland`, harm reduction → `thresholdsafe.com`, `knowyouroptions.me` (safe search off) |
| Result quality (2026-12-14 later, 5 queries from Open WebUI: CH price, software version, news, Swiss topic, how-to; 5 results asked) | before: 19 of 25 results with ≥ 1000 characters of text (6 shorter or empty); after Yahoo weight 1.8 and snippet-only dropped: 21 of 21 (python version and how-to return 3 instead of 5, the rest 5). Yahoo in the top 5 of SearXNG: 9 → 16 of 25 slots, Mwmbl 8 → 5. Exit check `ok` after |
| Exit gate tests | `/search` and `/load` answer `503 VPN exit check failed` (unit tests in `main.rs`, proven by removing the gate: both fail with 502) |
| Search from Open WebUI (general) | stocks → `investorplace.com`, `optionspilot.app`, `finance.yahoo.com` (6002 chars each); VAT → `estv.admin.ch` 2525, `klearconseils.ch` 3884, `vatcalc.com` 154; Gotthard → `gotthardtunnel.ch` 3746 |
| Search from Open WebUI (YaCy only, before the engine change) | `Mehrwertsteuer Schweiz` → 3 `https://www.ch.ch/…` pages, 4063–6002 chars; `docker compose healthcheck` → 3 `https://docs.docker.com/…`, 1884–3791 chars; `WireGuard configuration` → `wiki.archlinux.org`, `docs.openwebui.com`, 6002 chars each; 1.5 s |
| Leak capture `eno2` (searches, crawl, kill-switch test, 15 min) | outside the LAN only the VPN server's WireGuard port (+ host NTP to Canonical); DNS only the host's own the home DDNS name lookup (exit watch), no search or crawl name; no IPv6 |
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
