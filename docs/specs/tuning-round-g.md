# Tuning round G (after the benchmarks)

## Goal
More speed at equal quality for the main and uncensored model, then measure again; apply the fixes that wait for a llama recreate. Runs by itself after benchmark chain F (owner 2026-12-15).

Scripts: [`scripts/bench/chain-g/`](../../scripts/bench/chain-g/) (copy on ai-server `/home/ai/bench/chain-g/`). Results: ai-server `/home/ai/bench/results/chain-g.log` and `results/chain-g/<ts>/summary.txt`.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | Waiter starts G after `chain-f done` and no benchmark container left; G starts from chain F's final `models.ini` | `chain-g-wait.log`, `models.ini.before-g` |
| 2 | Baseline on the router: prompt tok/s (4.5k-token code prompt), gen tok/s (thinking prompt), MTP acceptance, HumanEval+ first 20, pause repro | `probe-router-before.json`, `quality-router-before.json`, `pause-before.json` |
| 3 | Sweep (standalone container, router stopped, VRAM peak ≤ 11,571 MiB): ctx 32k/48k/64k per slot each with the lowest `n-cpu-moe` that fits → MTP draft 2/3/4 → mlock off/on; each with probe + HumanEval+ 20 | `variants.json`, `fits.json` |
| 4 | Decision rule (below) picks the variant; `models.ini` main + uncensored, `stop-timeout = 600`, `API_PORT=127.0.0.1:<port>`; compose `ulimits memlock` only if mlock wins | `decision.json`, `models.ini.g` |
| 5 | After apply: health, gates (main, long prompt, nothink alias, uncensored, back to main), VRAM, API port on loopback only, TLS proxy reaches llama, router probe + HumanEval+ 20 vs baseline, pause repro: the first answer finishes | `checks.txt` |
| 6 | Any check in 5 fails → `models.ini`, `.env`, compose back from the `before-g` copies, router recreate, main gate | `chain-g.log` "ROLLBACK" |
| 7 | Open WebUI chat default: thinking capped at 8,192 tokens (`reasoning_budget_tokens` in the model's custom params) for main + uncensored; `webui.db` backup inside the LUKS volume first; restored if the check fails | `owui.txt` |
| 8 | Usage pill live test (`test-live.sh full`, benchmark flag removed) | `pill.txt` |
| 9 | Summary with before/after table; README "Tuning" and `power-and-speed.md` rows written by hand from it | `summary.txt` |

## Decision rule
- Quality: HumanEval+ first 20, greedy, thinking on (as the full run of 2026-12-14). A variant passes if base and plus each lose at most 1 problem against S0 (the live config, same container setup) and has no more truncated answers. One problem = run-to-run noise (MTP and batch size change float rounding); two = a loss.
- Speed: wins if generation ≥ +5 % with prompt ≥ −5 %, or prompt ≥ +5 % with generation ≥ −2 %, against the best so far.
- Context below the live 64k per slot is measured but never applied by G: OpenCode, Continue and Cline are set to 64k. Owner decides from the numbers.
- After apply, against the router baseline: both speeds ≥ −5 % and quality within the same rule, else rollback.
- The pill test is reported, never a rollback trigger: it tests the pill, not this change (e.g. with chain F's `parallel 2` its "1 waiting" case cannot happen).

## Why 600 s stop-timeout
A model switch asks the running instance to stop; after `stop-timeout` the router kills it, so a chat on the other model cut answers after 30 s (likely cause of "answers pause mid-way"). 600 s covers a full answer: 16,384 output tokens at ~30 tok/s ≈ 550 s. Cost: a user who asks the other model waits up to that long while someone's answer finishes.

## Not in G
- Coding default "Flash-Next plans, Qwen4 codes" (chain C pair C: pass_rate_2 58.0 % vs 43.3 % for Qwen4 → Qwen4, ~2× the time per case): goes into `clients/` and the wiki manual after G, with a note for friends; each plan ↔ build step switches the GPU model, which blocks chat users for the load time.
- Quality gains at equal speed: none of the swept flags change the model's math; the lever there is the thinking budget (item 7).

## Status (2026-12-16)
| # | State | Evidence |
|---|---|---|
| 1-3 | ✅ ran 2026-12-16 from 12:32 UTC | `results/chain-g/20261216T123204Z`; numbers in `docs/benchmarks.md` 2.4-2.6 |
| 4, 5 | ✅ applied, no rollback | live: `n-cpu-moe 38`, 3 slots × 64k, MTP draft off (does not load with 3 slots), `stop-timeout 600`, API on `127.0.0.1:<port>` only; HumanEval+ 20: 20/20 before and after; `mlock` not applied (the container does not accept it) |
| 6 | ➖ not triggered | |
| 7 | ✅ changed by measurement | chat thinking cap 1,024 (not 8,192) for main and uncensored, Deep and Code 8,192 → `default-chat.md` |
| 8 | ✅ | pill live test passed 2026-12-16 (the old test script failed on renamed fields and was rewritten) |
| 9 | ✅ | README "Tuning", `docs/benchmarks.md` |

## Rollback by hand
```sh
# ai-server, ~/HomeLab-AI-Server/Docker/Llama-Cpp (R = results/chain-g/<ts>):
cp -p $R/models.ini.before-g models.ini; cp -p $R/env.before-g .env; cp -p $R/compose.before-g docker-compose.yaml
sudo docker compose up -d --force-recreate llama-server
```
Open WebUI params: `owui-defaults.py restore` with the JSON in `owui-before-g.json`; `webui.db.bak-chain-g-*` in `/srv/webui/data/` (delete with the other `.bak` copies in the end steps).

## Decisions
- 2026-12-15 owner: after all benchmarks, tune for more speed at equal quality and better quality at equal speed, then measure again (chain G yes, starts by itself after chain F).
