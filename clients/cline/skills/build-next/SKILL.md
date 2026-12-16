---
name: build-next
description: Do the next unchecked step of docs/working/plan.md - test first, code with the edit tool, run the verify command, check it off, update progress.md
---
Do the Build step for the next `- [ ]` step of `docs/working/plan.md` only (Act mode).
1. Read `docs/working/progress.md` and `plan.md`; check the real state (`git status`, last verify command).
2. Test first, then code with the edit tool (never drafted in thinking), run the verify command after every file.
3. Passes: run the `finish` skill, mark `- [x]`, update `progress.md`, commit, stop.
