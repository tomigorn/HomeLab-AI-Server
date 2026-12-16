---
name: finish
description: Final gate before done - Format, Lint, Test, done-list, progress.md, commit
invokable: true
---
Before saying done (Agent mode): run Format (Rust: `cargo fmt`, then `cargo fmt --check`), Lint (`cargo clippy --all-targets -- -D warnings`, fix, never silence) and Test until all pass; check every item of `docs/working/spec.md` (or the task); update `docs/working/progress.md`; commit (`git add -A && git commit -m "<what>"`, never push); report in a few lines.
