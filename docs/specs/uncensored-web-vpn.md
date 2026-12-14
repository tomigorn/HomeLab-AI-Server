# Uncensored model: web search and browsing only through VPN

## Goal
Every model (main, uncensored, future ones) can search the web and read pages, and every request it causes leaves the house only through a VPN tunnel (gluetun, same provider as the mouse stack). No VPN → no web access (fail closed).

## What it does (2026-12-14)
- `Docker/Web-VPN` on ai-server ([README](../../Docker/Web-VPN/README.md)): gluetun (ProtonVPN WireGuard, kill switch, DNS through the tunnel), SearXNG (`127.0.0.1` only) and web-fetch (Rust) in gluetun's netns.
- Open WebUI search engine `external` → web-fetch `/search`: SearXNG results plus the text of the top pages, loaded by web-fetch through the tunnel. Open WebUI never resolves or opens a result URL (loader bypassed). Pasted URLs: loader `external` → web-fetch `/load`.
- web-fetch: http/https only, no credentials, no local names, every DNS answer and redirect target must be a public address; 12 s, 2 MiB, 6000 characters per page.
- Only Open WebUI reaches web-fetch; SearXNG, DNS and the control server are not reachable from outside the netns; web-fetch and SearXNG cannot open connections over `eth0`.
- **Paused**: stopped until the tunnel has its own WireGuard key (roadmap, By hand). Search answers "no results" meanwhile.

## Done-list
| # | Item | Verified by | State |
|---|---|---|---|
| 1 | `Docker/Web-VPN` on ai-server: gluetun (pinned, ProtonVPN WireGuard, own key file in `secrets/`), kill switch, DNS through the tunnel | exit IP `79.135.104.15` ≠ home; `eno2` capture: only VPN endpoint traffic, no DNS; no handshake → only handshake packets | ✅ with mouse's key for the test; own key: By hand |
| 2 | SearXNG (pinned) and a page loader (own Rust web-fetch instead of Playwright) in gluetun's netns; only Open WebUI may reach them (`gluetun/post-rules.txt`) | Open WebUI → 8088 works; host, llama-server, 8080/8000/53 dropped | ✅ |
| 3 | Open WebUI: search through web-fetch (SearXNG) in the netns; web search for every model (capability on both models and in the defaults) | config and model meta via API; stub chat: uncensored with web search tried the tunnel and failed closed | ✅ config; real search end-to-end after the key (verifier) |
| 4 | Checks like mouse: container health (eth0), netns watch timer, fastpi `ai-stats` status pull, alerts `AiWebVpnExitIsHome` / `AiWebVpnDown` / `AiWebVpnPaused`, smoke-test entry | unit + promtool tests; netns watch drill; smoke entry shows `paused` | ✅ |
| 5 | Privacy: no queries without VPN, no query logging (SearXNG; web-fetch logs counts only); README, privacy page, wiki | logs checked | ✅ |
| 6 | web-fetch refuses LAN and loopback targets | unit tests; live: of 12 URLs only `example.org` loaded | ✅ |

## Untouched
- API on :8080, Open WebUI login path.
- fastpi edge (no Traefik/Authentik changes: SearXNG has no public route).

## Decisions
- 2026-12-14: same pattern as `mouse` (gluetun netns, allow-list, netns watch) for consistency.
- 2026-12-14: web access first only for the uncensored model (owner); superseded the same day: all models (owner 2026-12-14), see below.
- 2026-12-14 (owner): web search for every model: main and uncensored get capability `web_search` true, `builtin_tools` false, `function_calling` legacy; `models.default_metadata` (`capabilities`) and `models.default_params` carry the same, so future models have it by default. Checked with a capture stub as the LLM endpoint: no tools sent for main, uncensored, even with native requested; search call goes to web-fetch `172.30.10.20:8088` only (fails closed while paused), no other host, no firewall drop counter moved. Backup `webui.db.bak-2026-12-14-websearch-all`.
- 2026-12-14: fail closed: tunnel down → web search errors instead of going direct.
- 2026-12-14 (owner): page loader option C, own small fetch service in Rust inside the netns (Open WebUI 0.14's Playwright loader fetches from the home IP).
- 2026-12-14: Open WebUI uses engine `external` (web-fetch, which asks SearXNG) instead of engine `searxng` + loader `external`: with a loader, 0.14 resolves every result host with the home DNS first (`validate_url`); with the loader bypassed it never touches a result URL.
- 2026-12-14: uncensored model `builtin_tools` off and legacy function calling: in native mode 0.14 gives the model `fetch_url`, which opens URLs from the home IP; users can switch function calling in chat controls, so the capability is what blocks it.
- 2026-12-14: tested with a copy of mouse's key (owner). Mouse's forwarded port changed 40 s after the tunnel came up; the guard stopped it at once and port-updater repaired mouse. The copy was deleted; the tunnel waits for its own key.

## Limits
- The user's message is the search query (query generation is off).
- Pasted URLs (any model): Open WebUI resolves the host and sends one probe request from the home IP before web-fetch loads the page (0.14, not configurable).
- A model's web search can be removed per model (capability `web_search` false); the defaults give every new model search, always only through the tunnel.
