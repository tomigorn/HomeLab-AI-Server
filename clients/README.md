# Coding clients: clarify → plan → build

Makes the local model work in small, checked steps instead of one long run. Why: in the [replay](../docs/roadmap.md#benchmarks-and-comparison) Qwen4 drafted whole modules in its hidden thinking, lost them at every context overflow, re-read the same files 9–14× and trusted false summaries.

| Step | Command | Thinking | Writes |
|---|---|---|---|
| Clarify | `/clarify <task>` | capped 8k tokens | `docs/working/questions.md`, then `spec.md` (done-list) |
| Plan | `/plan` | capped 8k tokens | `docs/working/plan.md` (steps with a verify command each) |
| Build | `/build-next`, repeat, best in a new session each time | capped 1k tokens | code, tests, `docs/working/progress.md` |

Rules for all three: [`AGENTS.md`](AGENTS.md) (code only through the edit tool, compiler check after every file, read files once, distrust summaries). Thinking cap = llama.cpp `reasoning_budget_tokens` per request; context 64k = `ctx-size` in `Docker/Llama-Cpp/models.ini`.

## OpenCode (v2.5)
```sh
# your machine, LAN or VPN; key from Docker/Llama-Cpp/secrets/api-keys:
export LLAMA_API_KEY=<key>
cp clients/opencode/opencode.jsonc ~/.config/opencode/opencode.jsonc
cp -r clients/opencode/agents clients/opencode/commands ~/.config/opencode/
cp clients/AGENTS.md <project>/AGENTS.md
```
| Part | What |
|---|---|
| `opencode.jsonc` | provider `llama`, model `qwen4-35b-a3b` with variants `think8k`, `think1k`, `nothink` |
| `agents/` | `clarify`, `plan` (edit only `docs/working/`), `build` (all tools, no `git push`) |
| `commands/` | `/clarify`, `/plan`, `/build-next`, each runs its agent |

Unattended: `opencode run --agent build "Do the next unchecked step of docs/working/plan.md."`

## VS Code: Cline
- Provider "OpenAI Compatible", Base URL `https://ai-api.holy-grail.ch/v1`, key, Model ID `qwen4-35b-a3b`, Context Window 65536.
- Copy `AGENTS.md` to the project root (Cline reads it) and `clients/cline/skills/*` to `<project>/.cline/skills/`.
- `/clarify` in Plan mode (read-only: questions), then Act mode for `spec.md`, `/plan`, `/build-next` (new task per step).
- Cline sends no thinking cap: the model thinks uncapped; the rules still forbid drafting code in thinking.

## VS Code: Continue
- `clients/continue/config.yaml` → `~/.continue/config.yaml` (key as secret `LLAMA_API_KEY`, never committed). Models: "Qwen4 plan" (8k cap) for `/clarify`, `/plan`; "Qwen4 build" (1k cap) for `/build-next`.
- `AGENTS.md` → `<project>/.continue/rules/agents.md`; `clients/continue/prompts/*` → `<project>/.continue/prompts/`.
- Plan mode is read-only: answer the questions there, then Agent mode for the files.

## Measured
Replay variant V2-orch (chain D on ai-server): same task as V2-fresh, stages clarify → owner answers → spec → plan → build sessions in one 240-min box, graded with the same rubric. Result: see the roadmap line.
