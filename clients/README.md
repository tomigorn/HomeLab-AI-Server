# Coding clients

Setup for OpenCode and VS Code (Cline, Continue) against the local model. Built from the chain D replay → [spec](../docs/specs/coding-setup.md).

| Part | What | Why (replay evidence) |
|---|---|---|
| [`AGENTS.template.md`](AGENTS.template.md) | template ≤ 40 lines: project commands, 10 rules, clarify → plan → build | a 35B model follows short rules |
| check after edit | OpenCode plugin: project check after every edit, failures appended to the tool result | runs that checked early stayed short and clean; first check at 99 min → 17 of 23 checks failed |
| formatter | OpenCode built-in formatters after each edit | 2 of 4 runs failed only on `cargo fmt` |
| `scout` subagent (opt-in) | read-only search in its own context, ≤ 15-line answer | v1 re-read the same files 11–14× after overflows; measured below: the main agent keeps thinking while it runs, so only for repo-wide searches |
| compaction | at 80 % of 64k, last 8k kept, no background summaries; tool output ≤ 400 lines / 20 kB | 13 overflows in v1, re-reads after each compaction |
| `finish` skill | Format, Lint, Test, done-list, commit | fmt/clippy passed only where run explicitly |

## `coding-auto`
One model name for every client: the queue sorts the task and takes ⚡ or 🎯 by itself, spec [coding-auto](../docs/specs/coding-auto.md). `#hard` / `#normal` in the message overrules it; hard tasks are checked once at the end, others with `#check`. Tested with Cline 3.0.77 (`scripts/bench/coding-auto/cline.sh`).

## Two modes by hand
| Mode | How | Models |
|---|---|---|
| ⚡ everyday (default) | agent `build`, or clarify → plan → build | Qwen4, thinking capped at 1k tokens (build) / 8k (clarify, plan) |
| 🎯 precise (opt-in) | `/clarify`, then `/plan-precise`, then `/build-next` | Flash-Next plans, Qwen4 codes |

🎯 switches the model on the server: Qwen4 is unloaded for everyone until the plan is written, then loaded again (each switch waits up to 10 min for running answers). Use it only when nobody else needs the AI.

## OpenCode (v2.5)
```sh
# your machine, LAN or VPN; key from Docker/Llama-Cpp/secrets/api-keys:
export LLAMA_API_KEY=<key>
cp clients/opencode/opencode.jsonc ~/.config/opencode/opencode.jsonc
cp -r clients/opencode/agents clients/opencode/commands clients/opencode/plugins clients/opencode/skills ~/.config/opencode/
cp clients/AGENTS.template.md <project>/AGENTS.md   # fill in the Project block
```
| Part | What |
|---|---|
| `opencode.jsonc` | provider `llama`: `qwen4-35b-a3b` (variants `think8k`, `think1k`, `nothink`), `qwen3.8-flash-next`; default agent `build`; formatter, compaction, tool output limits |
| `agents/` | `build` (default, all tools, no `git push`), `clarify`, `plan`, `plan-precise` (edit only `docs/working/`), `scout` (subagent, read-only, thinking off: same model instance, no switch) |
| `commands/` | `/clarify`, `/plan`, `/plan-precise`, `/build-next` |
| `plugins/check/` | after edit/write of a code file: `OPENCODE_CHECK`, else first line of `<project>/.opencode/check`, else `cargo check --all-targets` / `go vet ./...` / `tsc --noEmit` / `py_compile`; on failure the last 40 lines go into the tool result |
| `skills/finish/` | final gate before "done" |

Check config: `opencode debug config`, `opencode debug agents`. Unattended: `opencode run --agent build "<task>"`.

## VS Code: Cline
- Provider "OpenAI Compatible", Base URL `https://ai-api.holy-grail.ch/v1`, key, Model ID `coding-auto` (or `qwen4-35b-a3b`), Context Window 65536.
- `AGENTS.md` into the project root (Cline reads it); `clients/cline/skills/*` → `<project>/.cline/skills/` (`clarify`, `plan`, `build-next`, `finish`).
- No check hook: Cline's hook docs are stubs and contradict each other, so AGENTS.md rule 3 (run Build after every file) stands in. No `scout`: Cline's subagents only run in its CLI.
- 🎯: switch the model to `qwen3.8-flash-next` for the plan step only, then back.

## VS Code: Continue
- `clients/continue/config.yaml` → `~/.continue/config.yaml` (key as secret `LLAMA_API_KEY`, never committed). Models: "Qwen4 plan" (8k cap), "Qwen4 build" (1k cap), "Flash-Next plan" (🎯).
- `AGENTS.md` → `<project>/.continue/rules/agents.md`; `clients/continue/prompts/*` → `<project>/.continue/prompts/` (`/clarify`, `/plan`, `/build-next`, `/finish`).
- No hook and no subagents in Continue; same rule 3 as Cline.

## Measured
Replay task (MAM points Rust rewrite), same start, 64k context, `--agent build`, graded by `grade.sh`; benchmark flag set; results `/home/ai/bench/results/coding-setup/` on ai-server (2026-12-16).

| Run | Setup | Box | Result | What happened |
|---|---|---|---|---|
| cs-A2 | old (chain D orch set) | 45 min | 146 Rust LOC, builds, 8 tests, clippy ✗, fmt ✗ | 64 steps, 1 step cut at the 16k output limit |
| cs-B2 | new (this folder) | 45 min | no Rust source, does not build | 27 steps; called `scout`, then thought 13 min (57k chars) in parallel and hit the 16k output limit; check plugin silent because `Cargo.toml` sat in a subfolder (fixed since, tested) |
| cs-B | new, thinking uncapped (sandbox lacked the variants) | 60 min | no Rust source | 2 steps cut at 16k output, 55k-char thinking parts |
| cs-A3, cs-A4 (cap holds) | old | 45 min each | A3: builds, tests do not compile, 458 LOC; A4: builds, 28 tests, 822 LOC; clippy ✗, fmt ✗ | thinking ≤ 1,024 tokens per call, no step cut |
| cs-B3, cs-B4 (cap holds) | new | 45 min each | B3: builds, 28 tests, 686 LOC; B4: does not build, 524 LOC; clippy ✗, fmt ✗ | same; check plugin loaded |
| cs-precise | `plan-precise` from the chain D spec | 15 min | 13-step `plan.md` in 5 min incl. model switch, each step with files + verify | Qwen4 `plan` in chain D: 10 steps in 6 min |

- No gain shown for the new setup: 2 runs per arm with the thinking cap holding (cs-A3/A4, cs-B3/B4), 1 of 2 runs green in each arm; the spread between runs is larger than between setups.
- The 1k thinking cap did not hold in the A2/B2 replays (reasoning parts up to 57k chars; chain D ≤ 4.4k). Cause (2026-12-16, request bodies captured): the replay harness passed `--model llama/qwen4-35b-a3b` next to `--agent build`, and OpenCode's CLI model replaces the agent's `#think1k`, so no `reasoning_budget_tokens` was sent; OpenCode's title call never sends one either. The router, the queue and 3 parallel slots hold the cap (512 → 512 each). Fixed: server default `reasoning-budget = 8192` for requests without a cap (`Docker/Llama-Cpp/models.ini`, test `test_thinking_cap.py`), and the harness drops `--model` when `--agent` is given without `--variant`. The everyday agent in real use (`opencode` with agent `build`) sent `reasoning_budget_tokens: 1024` all along. A/B rerun 2026-12-17 with the cap holding (rows cs-A3/A4, cs-B3/B4): both setups 28 tests in one of two runs, no gain shown for the new setup; details in the [spec](../docs/specs/coding-setup.md). `small_model` now uses `#nothink` (title calls no longer think up to 8k).
- Check plugin: real OpenCode run in the sandbox, a type error in `sub/src/lib.rs` appears in the write result (`[check failed: cargo check … in sub]`).
