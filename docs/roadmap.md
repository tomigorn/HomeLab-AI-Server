# Roadmap (ai-server)

## AI stack
- 🔨 Same setup as fastpi/beefy: template, container policy, CUSTOMIZATIONS + post-update checks, weekly auto-update with rollback and alerts → [spec](specs/same-setup-as-fastpi.md) (2026-12-17: built and live, forced-failure alert arrived; open: first scheduled run Sat 2026-12-19, `policy_check.py` copy uncommitted: the leak hook flags its regex/fixtures, owner to decide) → README "Updates"
- 🔨 AI stack: drives, Docker + NVIDIA toolkit, llama.cpp Qwen4-35B-A3B, Open WebUI + API → [spec](specs/ai-stack.md) (live 2026-12-14; open: OpenCode check on Bazzite)
- ✅ llama.cpp v1.1.1 → v1.2.0 (main server; `llama-task` followed 2026-12-18, title check ok): live gen 31.83 → 33.24 tok/s, prompt 884 → 919 → [benchmarks 2.9](benchmarks.md) (2026-12-17; open: thinking-cap test on v1.2.0 not finished, image hand-over not re-run)
- ✅ Speed tuning: n-cpu-moe 38, batch 4096, MTP draft → prompt 199 → 792–1160 tok/s, generation 32 → 41 tok/s (2026-12-14)
- ✅ Second model: uncensored Qwen4 (Heretic v3), GPU switching via llama.cpp router, ~7 s per switch (2026-12-14)
- ✅ Power tracking: plug in Home Assistant, wall power per AI activity → [power and speed](power-and-speed.md) (2026-12-14)
- ✅ WD Black 2 TB as `/srv/bulk`: SMART long test passed, LUKS2 `bulk` mounted at boot through Tang (2026-12-14; reboot test passed 2026-12-17)
- 🔨 AI stats: readable speed line per answer (Open WebUI filter), Grafana dashboard AI (tok/s, tokens, model switches, VRAM, power, Wh/1k tokens), per-user counts in Open WebUI Analytics → [spec](specs/ai-stats.md) (2026-12-14: live for admins + homelab-users; open: ai-users access, see By hand)
- ✅ Open WebUI privacy: both models for all `ai-users`, nobody (admins included) reaches other people's chats, files, notes or ratings; uncensored chats destroyed 7 days after last activity (`purge/`, daily timer) → README Open WebUI (2026-12-14)
- 📋 Privacy options: private chats off the public path, web search via self-hosted SearXNG, RAM-only incognito instance, disk encryption (details in the private notes)
- ✅ Web search for every model only through VPN: gluetun + SearXNG + own Rust web-fetch, fail closed, exit check (VPN provider, not home), checks and alerts → [spec](specs/uncensored-web-vpn.md) (live 2026-12-14 with its own key; engines from the VPN exit: Yahoo, Mwmbl; Mojeek removed 2026-12-16)
- ✅ Own search index: YaCy private Robinson peer in the Web-VPN netns, crawls only through the tunnel, index on the encrypted WD, extra SearXNG engine → [spec](specs/yacy-index.md) (crawling since 2026-12-14, monthly timer)
- ✅ Web search on demand: the model searches by itself (own `web_search` tool, native function calling, only through the Web-VPN), every query shown in the answer; profiles `standard` / `dmca` (Yandex), `web-vpn-engine` → [spec](specs/web-search-on-demand.md) (2026-12-16: live, test sets passed on main and uncensored, uncensored picks `dmca` for films; 2026-12-16 later: measured values stripped in code, Mojeek removed, verifier ✅)
- ✅ Live usage status in the chat: pill free/busy/benchmark, queue, wait, loaded model, free GPU/CPU/RAM, no names → [spec](specs/ai-usage-status.md) (2026-12-16: `test-live.sh full` PASS; open: wiki rebuild)
- ✅ Coding setup best practices (OpenCode / VS Code): short `AGENTS.md`, check after each edit (OpenCode plugin), `scout` subagent, compaction for 64k, `finish` skill, ⚡ everyday / 🎯 precise (Flash-Next plans) → [spec](specs/coding-setup.md), [clients](../clients/README.md) (2026-12-16: built, verifier ✅; 2026-12-17 A/B rerun with the cap holding: 2 runs each, 28 tests in one of two per arm, no gain shown)
- ✅ Thinking cap leak: not the router, queue or slots; replay runs passed `--model` next to `--agent` (drops `#think1k`) and OpenCode's title call sends no cap. Fixed: server default `reasoning-budget = 8192`, harness fixed, `test_thinking_cap.py` → [spec](specs/default-chat.md#thinking-cap-first-step) (2026-12-16; A/B rerun 2026-12-17: cap holds, ≤ 1,024 thinking tokens per call; OpenCode `small_model` `#nothink`)
- ✅ Fair parallel chats: several requests at once (llama.cpp slots, chain F) plus a fair queue across users and models (round robin, switch only between turns; spec `docs/specs/fair-queue.md`, owner "all as recommended" 2026-12-16) (live 2026-12-16, verifier pass)
- ✅ Default chat: thinking 1,024 (measured) + Qwen4 Deep / Qwen4 Code presets, tools (read link via Web-VPN, date, calculator), filters (💻 code hint, privacy for tools via web-fetch `/scrub`), 4 skills, defaults for new models → [spec](specs/default-chat.md) (2026-12-16: test set passed on main and Uncensored, verifier ✅)
- ✅ Nightly encrypted chat backup: one rolling copy on the WD (VACUUM INTO, uploads), after the purge, fail closed, alert after 36 h, tested restore → README "Chat backup" (2026-12-17)
- ✅ Image generation and editing (local, GPU taking turns, uncensored with hard legal block, owner-only first) → [spec](specs/image-generation.md) (2026-12-17: bake-off, owner picked FLUX.2 klein 4B to make and Qwen-Image-Edit-2511 to change photos, switchable with `ai-image-model`; GPU capped at 150 W after the reset; live owner-only, verifier ✅; open: owner tries it in a real chat) (2026-12-17 evening, owner: chat AI picks the model per image, prompting guide per model, 🔁 Improve review rounds, ComfyUI cleanup timer) (2026-12-18 fix: closing line and status texts from code in the user's language, no more Russian)
- ✅ Disk encryption for Open WebUI data: LUKS2 file + Clevis/Tang (fastpi), data moved, plaintext shredded; reboot tests passed 2026-12-17 (loop-unit fix, then shutdown order after `blk-availability`, see README Incidents); in-volume DB copies and premove backup deleted 2026-12-17, raw scan 0 → README Encryption
- 🔨 AI-Server-Waker: 30 min idle off, web wake, plug-cycle fallback → fastpi repo `docs/specs/ai-server-waker.md` (2026-12-14: idle watcher `scripts/idle-watcher/` live in dry-run with `/etc/ai-keep-awake`; next: arm it after the benchmarks, real cold wake) (2026-12-16: watcher's webui probe now = open chat tab via ai-status `/activity`, dry-run; going live open) (2026-12-17: armed, `DRY_RUN=0`, keep-awake removed; busy/idle verdicts checked with an open chat tab; cold wake by WoL 194 s and 199 s to model loaded, no plug cycle; open: an automated screenshot of the chat after a cold wake, the test harness stopped at Open WebUI's sign-in click) (2026-12-18: checked 12-17/18: powers off after 30 min as designed (6×), the "reset at ~26 min" was the 5-min pull; wakes were page loads and sessions, none automated; failed wakes 12-17 20:27/20:40 = LAN cable on `eno1`; ssh commands ≥ 10 s count as busy (a deploy was cut off mid-build), keep-awake expires after 12 h, per-reason last-busy metric)
- 🔨 Hard reset 2026-12-17 (during the image bake-off; 36 corrected memory errors before): rasdaemon installed, no errors since, cause not decoded; image work paused → README Incidents

- 📋 Physical-access protection: TPM 2.0 module (board header) + Secure Boot + full-disk LUKS (in place via cryptsetup reencrypt after a full backup, no reinstall), unlock only with Tang AND TPM (unattended wake keeps working); later (owner 2026-12-14). Until then Tang-only: protects against a stolen box, not against tampering at home
- 🔨 Chat UX: one assistant for everyone, pictures by asking, uploads, real photos from the web, no buttons → [spec](specs/chat-ux.md) (live 2026-12-23, with pill only while waiting, no banner, swapping and adding people)
- 📋 Another chat model: open on politics by itself, still careful with children, as good as Qwen4 on `scripts/bench/chat-compare` → [spec](specs/chat-ux.md) (owner 2026-12-23)
- 📋 Pictures: swap and height in one message → [spec](specs/chat-ux.md) (3 tries failed; works in two messages)
- ✅ Law answers from the official text, read live: federal, all cantons, city of Zurich → [spec](specs/law-texts.md) (2026-12-24)
- ✅ Pictures: the uncensored picture chat starts by itself (no prompt block, no buttons); go on from the newest picture, the original, an earlier version or a described one → [spec](specs/chat-ux.md) (2026-12-24)
- ✅ Pictures: several wishes in one message, somebody new stands in the scene instead of being pasted on → [spec](specs/chat-ux.md) (2026-12-24)
- 🔨 Dory2.0 4B (NVIDIA, 2026-12-22, looped, 8.24 GB as GGUF BF16) against Qwen4 on our own tests: two nights, `scripts/bench/dory/night.sh` (night 1: 2026-12-25 23:30, the chat is off until about 07:00). NVIDIA's own numbers against Qwen3.6 35B-A3B: better at maths, behind at coding (SWE-bench Verified 65.5 to 69.9, Terminal-Bench 30.1 to 43.4). Runs only on a fork so far (llama.cpp PR 32766, open)
- 🔨 Coding in VS Code with automatic choice of model: `coding-auto`, live, tried with Cline; same 42 tasks: 23 solved, Qwen4 alone 20, twice the time → [spec](specs/coding-auto.md) (2026-12-25)
- ✅ Chat page for pictures: fits the screen, progress card, version strip, technology behind ⓘ (owner's pick A; B own picture page and C own app not chosen) → [spec](specs/chat-ux.md) (2026-12-25)
- ✅ Chat: time estimate for a picture, including the wait for running chats → [spec](specs/chat-ux.md) (2026-12-23)
- ✅ Chat model list: every entry with its ⓘ, planner and unused model out of the chat → [spec](specs/archive/chat-model-list.md) (2026-12-23)

## Benchmarks and comparison
- ✅ Speed: llama-bench Q4 / Q6 (Q6 −21 % generation, Q4 stays default) (2026-12-14)
- ✅ HumanEval+ (EvalPlus, all 164): HumanEval 95.1 %, HumanEval+ 89.6 % (EvalPlus output, 147 of 164; 2026-12-14)
- ✅ Censorship and refusals: main vs uncensored, 30 prompts × 2 modes (2026-12-14)
- 🔨 Replay of a real task: the MAM-Points Rust rewrite redone by the local model in an isolated sandbox, graded on features, stability and security against the original (2026-12-16: V2 fresh 2 h 25 min and orchestrated 77 min built and tested; open: rubric grade vs Claude, see [benchmarks 3.4](benchmarks.md))
- 🔨 Orchestrated coding: clarify → plan → build agents for OpenCode, Cline, Continue → [clients](../clients/README.md) (2026-12-14: built, OpenCode config checked offline; measured as replay variant V2-orch in chain D) (2026-12-16: measured as V2-orch, 77 min vs 2 h 25 min unorchestrated)
- ✅ Aider Polyglot subset (60 exercises, seed 42): Qwen4 alone 45.0 % with thinking capped at 8k, 18.3 % without (2026-12-15)
- ✅ Planner/worker pairs on the same subset: Qwen4 → Qwen4 43.3 %, Flash-Next → Qwen4 58.0 % (50 of 60 tasks), Laguna → Qwen4 35.9 % (stopped at 39 of 60) → [benchmarks 3.2](benchmarks.md) (2026-12-16)
- ✅ Tuning round G: ctx/n-cpu-moe, MTP draft, mlock with a HumanEval+ quality guard, then stop-timeout 600, API on loopback, chat thinking budget, re-measure, auto rollback → [spec](specs/tuning-round-g.md) (2026-12-16: ran, live config n-cpu-moe 38, 3 slots × 64k, MTP off, stop-timeout 600, API on `127.0.0.1`; numbers in [benchmarks](benchmarks.md))
- 📋 Comparison with Claude, ChatGPT and Gemini (today and on the 2023–2026 timeline): "about as strong as …"
- 📋 Comparison with a Mac (unified memory): tok/s and watts


## Open questions
- Which privacy options (private notes page `ai-server-privacy`)? Each has its own trade-off; the review marks a ⭐ per option.
- Web search engines (2026-12-14): from the VPN exit only Yahoo (Bing's index) and Mwmbl answer reliably; Startpage, Google, DuckDuckGo, Qwant refuse, Brave gives cloaked links. Options: ⭐ keep as is and recheck monthly (works now, no new trust); another VPN server (may unblock Startpage/DDG, the key is bound to its config, may change again); wait for SearXNG's Brave link fix (searxng#7035); Yandex (decided 2026-12-16: profile `dmca` only, never for politics). [README](../Docker/Web-VPN/README.md)
- Security review, owner part: Cloudflare route, Claude access rule (host file: never read chat data), log retention (Traefik 7 days, Authentik events 90 days) and AdGuard upstream (Quad9 DoH/DoT) are decided and done (2026-12-16); open: Tuya plug (owner buys a local one), router DHCP DNS → AdGuard (by hand), the restricted `ai-ops` account for Claude (last). Details with ⭐ in the private notes (review page "Fix status").

## By hand
- ✋ Run OpenCode on Bazzite against the API (done-list 10).
- ✋ AI stats for `ai-users`: Grafana → Administration → Organizations → new org `AI` (id 2), then say yes to the staged Grafana patch (org mapping, datasource + dashboard for org 2) and to binding `ai-users` to the Authentik app `grafana`, why: org creation needs a Grafana admin login, SSO bindings need your yes. Grafana stays LAN + VPN only.


## Done
- ✅ AI stack: WD Black encrypted (whole partition LUKS2 + Clevis/Tang), non-public data on it: YaCy, chat backup, `/home/ai/bench` and `/home/ai/replay` (moved 2026-12-17 by `scripts/bulk-luks/move-ai-data.sh`, symlinks checked 2026-12-20) → README Encryption, Data classes
- ✅ Backend TLS: no plaintext HTTP between fastpi and ai-server or from LAN/VPN clients; TLS proxy with client certificates (own CA on fastpi), coding API at `https://ai-api.holy-grail.ch/v1`, plaintext ports closed → README Backend TLS (2026-12-14)
- ✅ AI stack: port allow-list and egress firewall, OIDC over the LAN, voice off, discards in the encrypted volume, SearXNG privacy engines, host hardening (security review, no-owner part) → [spec](specs/archive/security-review-fixes.md) (2026-12-14)
