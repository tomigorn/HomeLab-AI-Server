---
name: build-next
description: Do the next unchecked step of docs/working/plan.md, verify it, then stop
invokable: true
---
Do the Build step of the working rules for the next `- [ ]` step of `docs/working/plan.md` only (Agent mode): check the real state first, test first, code with the edit tool (never drafted in thinking), run the verify command after every file, then mark it `- [x]`, update `docs/working/progress.md`, commit and stop.
