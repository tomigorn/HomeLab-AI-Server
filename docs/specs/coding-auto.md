# Coding in VS Code: one entry, the model is chosen automatically

Status: 📋 waits for the owner's OK (2026-12-24)

## Goal
In VS Code there is one model, `coding-auto`. It looks at the task, decides whether it is normal or hard, and uses the models the way they measured best. Nobody switches anything by hand.

## What was measured ([benchmarks 3.2](../benchmarks.md))
| Setup | Solved (same 50 tasks) | Time per task |
|---|---|---|
| Qwen4 alone, thinking up to 8k | 42 % | about 5 min |
| Qwen4 plans, Qwen4 builds | 38 % | about 7 min |
| **Flash-Next plans, Qwen4 builds** | **58 %** | about 14 min, 173 model loads for 50 tasks |
| Laguna plans, Qwen4 builds (first 39 tasks) | 36 % (Qwen4 alone there: 51 %) | about 17 min |

So there are two useful ways: Qwen4 alone, and Flash-Next as planner. Not measured: Flash-Next building by itself, and how well a model can tell hard tasks from normal ones.

## How it works
1. VS Code sends the task to `https://ai-api.holy-grail.ch/v1`, model `coding-auto`. The queue (`llama-queue`, Rust) in front of the models handles that name.
2. New task: Qwen4, which is loaded anyway, sorts it: **normal** (question, small edit, one file, clear error) or **hard** (new feature over several files, design, tricky algorithm, a second failed attempt).
3. Normal: Qwen4 does it.
4. Hard: Flash-Next writes the plan once, then Qwen4 is loaded again and builds along that plan. The plan is added to every later request of the same task, so the model switches once there and once back, not at every step.
5. The first answer starts with one line: which way was taken and why. `#normal` or `#hard` in the message overrules the choice.

## The catch
Only one of the two models fits on the card. While Flash-Next plans (about 5 min with the switch, measured once), nobody gets an answer in the chat. See question 1.

## Done-list
| # | Item | Verified by |
|---|---|---|
| 1 | `coding-auto` in `/v1/models`, chat and streaming, tool calls untouched | unit tests; real request |
| 2 | The sorting: 30 invented tasks, at least 25 as a person would sort them, under 3 s | table here |
| 3 | A hard task: exactly one plan, two model switches, the plan in every later request | queue log (counts), real Cline run |
| 4 | Others are chatting: behaves as decided in question 1 | test with two accounts |
| 5 | Flash-Next does not load or answers nothing: Qwen4 goes on alone and says so | unit test, forced once |
| 6 | Plans and tasks only in RAM, never in a log, gone after 12 h | code review, log check |
| 7 | Measured on the same 50 tasks: `coding-auto` against Qwen4 alone, solved and time | table here; stays only if it solves more |
| 8 | Setup page for VS Code (Cline, Continue) in `clients/README.md` and the wiki | done once from the page |

## Untouched
The chat ("Assistant"), the picture tools, the models `qwen4-35b-a3b` and `qwen3.8-flash-next` under their own names, the ⚡/🎯 commands for OpenCode.

## Open questions
1. What happens to a hard task while somebody else is chatting?
   - **a** ⭐ Flash-Next only when nobody else has used the AI in the last 10 minutes, else Qwen4 plans itself. Nobody waits; hard tasks then get the weaker way.
   - **b** Always Flash-Next. Best result for coding; everybody else waits about 5 minutes each time.
   - **c** Ask in VS Code each time. Full control; one more step per hard task.
2. Which VS Code extension is set up and tested first?
   - **a** ⭐ Cline: works through a task by itself (reads, edits, runs commands), where a plan helps most.
   - **b** Continue: more for questions and single edits, lighter.
