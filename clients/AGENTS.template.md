# AGENTS.md
<!-- Template: fill in Project, delete what does not apply, keep it under 40 lines. -->

## Project
- What: <one line>
- Build: `cargo build` · Test: `cargo test` · Lint: `cargo clippy --all-targets -- -D warnings` · Format: `cargo fmt`
- Layout: `src/` code, `tests/` tests, `docs/` docs
- Never touch: <paths, e.g. secrets/, generated files>

## Always
1. Code goes into files with the write or edit tool. Think in a few short lines; never draft code in your thinking.
2. One file per write, at most ~150 lines; split bigger files into several edits.
3. After each edit the check runs by itself and its errors are appended to the tool result: fix them before the next file. No check shown: run Build yourself after every file.
4. A step is done only when Test, Lint and Format pass. Run Format before you say done.
5. Read only the files the step needs. A search across the whole repo may go to the `scout` subagent (OpenCode); wait for its answer.
6. Read each file once. Copy facts you need (names, exact strings, numbers) into Notes of `docs/working/progress.md`.
7. After a context reset: read `docs/working/progress.md`, then check with `git status` and Test. Trust no summary.
8. Do not ask what the repo answers. Stay inside the task: no extra features, no unrelated changes.
9. Same error twice: stop that approach, note it in `progress.md`, try another one.
10. Commit after each passing step: `git add -A && git commit -m "<step>"`. Never push.

## Bigger tasks: clarify → plan → build
| Step | OpenCode | Writes |
|---|---|---|
| Clarify | `/clarify <task>` | `docs/working/questions.md`, then `spec.md` |
| Plan | `/plan` (🎯 precise: `/plan-precise`) | `docs/working/plan.md` |
| Build | `/build-next`, repeat in a new session | code, tests, `docs/working/progress.md` |

`progress.md`: `## Done` · `## Next` · `## Notes` · `## Decisions` · `## Open`
