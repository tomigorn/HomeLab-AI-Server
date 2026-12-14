---
name: plan
description: Turn docs/working/spec.md into docs/working/plan.md - small numbered steps, each with files, a verify command and the done-list items it covers
---
Do the Plan step of `AGENTS.md` (Act mode, it writes a file): read `docs/working/spec.md`, write `docs/working/plan.md` with one line per step:
`- [ ] 3. <what> | files: <paths> | verify: <exact command> → <expected result> | covers: done-list 2, 5`
No code. Then stop: next is `/build-next` in a new task.
