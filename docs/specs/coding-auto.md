# Coding in VS Code: one entry, the model is chosen automatically

Status: 🔨 live since 2026-12-25 (owner's OK 2026-12-24: 1a, 2a); item 7: a small lead, within chance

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
1. VS Code sends the task to `https://ai-api.holy-grail.ch/v1`, model `coding-auto`. The queue (`llama-queue`, `src/coding.rs`) in front of the models handles that name.
2. New task: Qwen4, which is loaded anyway, sorts it in about 1 s: **normal** or **hard**.
3. Normal: Qwen4 does it.
4. Hard: Qwen4 first only reads the code. Its first attempt to change a file is held back; Flash-Next writes the plan from the task and everything read, then Qwen4 is loaded again and builds along it. The plan is added to every later request of the task: one switch there, one back. Clients without tools (Aider) get the plan at once.
5. The first answer starts with one line: which way was taken. `#normal` or `#hard` in the message overrules the choice.
6. A hard task, or any task with `#check` in the last message: when the work is reported as done, Qwen4 checks it once with fresh eyes (it sees the task, the report and the project) and fixes what it finds.
7. A conversation above about 48k tokens loses its oldest results, thoughts and written texts, down to about 26k; the task, the plan and the latest steps stay.
8. Others active, or the planner fails: Qwen4 alone, with more thinking (measured better than Qwen4 planning for itself: 42 % against 38 %).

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

## Results (2026-12-25)
| # | State | Evidence |
|---|---|---|
| 1 | ✅ | `tests/coding.rs` against a fake model server; listed and answered through `ai-api.holy-grail.ch` |
| 2 | ✅ | `scripts/bench/coding-auto/sort.py`: 29 of 30, and 15 of 16 fresh tasks; about 1.2 s. No normal task was taken for hard |
| 3 | ✅ | real Cline run: "job scheduler" with priorities, retries, timeouts, cancelling: one plan (249 s with loading), 16 of 16 of its own tests, 22 min. Qwen4 alone on the same task: 9 min, also 16 of 16 |
| 4 | ✅ | test with two users |
| 5 | ✅ | test; seen for real when a plan ran into the time limit |
| 6 | ✅ | only counts and seconds in the log |
| 7 | ⚠️ | solves more, but within chance: table below |
| 8 | ✅ | `clients/README.md`, wiki "Coding tools" |

Night run 2026-12-25, Aider Polyglot, the same 42 tasks in every column (410 min limit; `scripts/bench/coding-auto/night.sh`):
| | Solved | At the first try | Per task |
|---|---|---|---|
| Qwen4 alone, thinking up to 8k | 20 (48 %) | 3 | 286 s |
| **`coding-auto`** | **23 (55 %)** | 8 | 579 s |
| Flash-Next plans every task (run C) | 27 (64 %) | 15 | 855 s |

- `coding-auto` solved 6 tasks that Qwen4 alone did not, and missed 3 that it did: a lead, no proof.
- 54 plans, median 234 s, longest 271 s, none failed. 64 of 157 requests were sorted as hard.
- What is left on the table lies in the sorting: exercises that look small count as normal, though a plan would have helped. `#hard` gets the plan by hand.

Found with the real client: Cline puts a reminder behind the task (only the reminder was sorted), and sets no limit for an answer (one ran in a loop for 38,000 tokens; now 16,384 at most). The first plans were 2,300 words with whole functions, 7 to 15 min; now at most 500 words, 4 min.

## Decisions
- 2026-12-24, owner: Flash-Next only when nobody else used the AI in the last 10 minutes; Cline first.
- 2026-12-26, owner: the check only for hard tasks or with `#check` (it cost 6 to 20 minutes each time); shorten long conversations less often.
