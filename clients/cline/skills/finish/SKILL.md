---
name: finish
description: Final gate before saying a task or step is done - Format, Lint, Test, done-list check, progress.md, commit
---
Do these in order; fix and repeat until all pass.
1. Format: the Format command from AGENTS.md (Rust: `cargo fmt`), then check it is clean (`cargo fmt --check`).
2. Lint: the Lint command (Rust: `cargo clippy --all-targets -- -D warnings`). Fix the warnings, do not silence them.
3. Test: the Test command; all pass.
4. Done-list: go through `docs/working/spec.md` (or the task) item by item; each one met, checked by a command or by looking.
5. Update `docs/working/progress.md` (Done, Next, Open) and commit: `git add -A && git commit -m "<what>"`. Never push.
6. Report in a few lines: what is done, the check results, what is open.
