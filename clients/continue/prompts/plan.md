---
name: plan
description: Write docs/working/plan.md from docs/working/spec.md
invokable: true
---
Do the Plan step of the working rules (Agent mode): read `docs/working/spec.md`, write `docs/working/plan.md` with one line per step: `- [ ] 3. <what> | files: <paths> | verify: <exact command> → <expected result> | covers: done-list 2, 5`. No code, then stop.
