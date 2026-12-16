# Coding setup best practices (OpenCode, VS Code)

## Goal
The coding clients get the most out of the local model with little setup: short rules, a check after every edit, small context use, and an opt-in precise mode. Built from the chain D replay results.

## Evidence (chain D replay, `/home/ai/replay/runs/*-d-v2*`, 2026-12-16)
| Run | Result | What the transcript shows |
|---|---|---|
| v1 (64k, 2026-12-14) | 3 writes in 4 h | 13 context overflows (one per ~14 min), same files re-read 11–14×, first `cargo check` at 158 min |
| V2-fresh (128k, 2 h 25) | 59 tests, fmt ✗ | 4 compactions, first check at 99 min after 23 edits in a row, 17 of 23 checks failed; code drafted in thinking (113k-char part) |
| V2-orch (clarify→plan→build, 77 min) | 33 tests, fmt+clippy ✓ | checks within 1–5 min, 0–1 compactions per session, 3 % of thinking parts hold code |
| V2a (128k thinking, 3 h) | 31 tests | 5 compactions, re-reads after each, a third of thinking parts draft code |
| V2b (128k nothink, 57 min) | 32 tests, fmt ✗ | first check at 5 min, 72 checks, edit streak ≤ 7, never ran `cargo fmt` |
| V2c (4×60 min with feedback) | 25 tests | fixed the gates, never more tests |

Conclusions: checking right after each edit keeps runs short and clean; fmt/clippy pass only where they are run explicitly; long sessions hit compaction and re-read files; thinking without a cap drafts code and costs time. Subagents were never used (no evidence either way).

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | `clients/AGENTS.template.md` (copied as `AGENTS.md`) ≤ 40 lines (project commands, 10 rules, clarify → plan → build table); OpenCode loads it from the project root, Cline from the root, Continue as `.continue/rules/agents.md` | `wc -l`; README |
| 2 | Check after each edit: OpenCode plugin `clients/opencode/plugins/check/` runs the project check (env `OPENCODE_CHECK`, `.opencode/check`, else Cargo/Go/TS/Python detected) after edit/write and appends failures (last 40 lines) to the tool result; built-in formatters on | real OpenCode run in the replay sandbox: a type error shows up in the tool result |
| 3 | Context: `scout` subagent (read-only, own context, ≤ 15-line answer, same model instance with thinking off = no model switch); compaction at 80 % of 64k, last 8k tokens kept, no background summaries; tool output capped at 400 lines / 20 kB | `opencode debug config`; replay transcript |
| 4 | One skill `finish` (Format, Lint, Test, done-list, commit) for OpenCode and Cline, a prompt for Continue | files; replay run |
| 5 | Two modes: ⚡ everyday = Qwen4 (default agent `build`, thinking capped 1k); 🎯 precise = `/plan-precise` on Flash-Next, then `/build-next` on Qwen4; documented as "switches the model, blocks others" | config check; short Flash-Next plan run |
| 6 | Measured: same replay task, 60 min each, 64k, new setup (B) vs old (A), graded by `grade.sh`; benchmark flag set while measuring, removed after | `/home/ai/bench/results/coding-setup/`; results below |
| 7 | Docs: `clients/README.md`, wiki `ai/coding.md` with "What changed", roadmap row | review; verifier |

## Untouched
- llama.cpp router settings and models; Open WebUI; Aider setup.
- Cline/Continue get no post-edit hook: no documented, stable hook to append output for the model (Cline's hook docs are stubs that conflict; Continue has none). The AGENTS.md rule "run Build after every file" stands in.

## Decisions
- 2026-12-15, owner: build it from the chain D result, without a separate spec OK ("wait for chain d, then also apply these things").
- Check after edit = compile/type check only (seconds); tests stay in the step end and `finish`, a full test run after every edit is too slow.
- Planner switch: only as an explicit agent/command, never the default, because it unloads Qwen4 for everyone (router `stop-timeout` 600 s waits for running answers).
- No compaction model of its own and no background summaries: on 3 shared slots every extra request takes a slot from someone.

- 2026-12-16, measured: `scout` is opt-in (repo-wide searches only). OpenCode runs subagents in the background and the main agent kept thinking meanwhile (13 min, 16k output limit in cs-B2).
- 2026-12-16: the check plugin looks for the nearest `Cargo.toml` / `go.mod` / `tsconfig.json` above the edited file (cs-B2: project in a subfolder, plugin stayed silent).

## Status (2026-12-16)
- Built and documented; measured: no gain shown (cs-B2 45 min: no build; cs-A2 old setup: 8 tests). Details: "Measured" in [`clients/README.md`](../../clients/README.md).
- 🎯 precise works: Flash-Next writes a 13-step plan with OpenCode tools in 5 min incl. the switch.
- Open: the 1k thinking cap does not hold in OpenCode on the 3-slot router (reasoning parts up to 57k chars; chain D ≤ 4.4k; direct API calls hold it). Biggest lever now; rerun A/B after it is fixed.
- Replay harness: `run.sh --agents DIR` now also installs `plugins/`, `skills/` and merges `DIR/config.json` (ai-server only, backup `sandbox/run.sh.bak-coding`). The sandbox config has no thinking variants unless `config.json` adds them: without them `#think1k` silently means uncapped (cs-B).
