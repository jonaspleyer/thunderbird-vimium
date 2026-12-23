---
description: Record a developer-ratified project decision as a numbered record
---

Record a new project decision. **Only the developer ratifies a decision** — you draft it and
write it down after they have decided. If the decision has not actually been made yet, stop
and ask the developer with `AskUserQuestion` first (see `AGENTS.md` §4).

Input (what the developer decided): $ARGUMENTS

Steps:

1. Read `.claude/decisions/INDEX.md` and find the next free zero-padded number `NNNN`.
2. Copy `.claude/decisions/TEMPLATE.md` to `.claude/decisions/NNNN-<short-slug>.md` and fill
   in **every** field. Decider is always the developer. Set status to `Accepted` (or
   `Accepted (pending confirmation)` only if the developer still needs to confirm a detail).
3. In the "Key bindings defined here" section, list every binding as `context + keys → action`
   so `/check-decisions` can parse it. Omit the section if the decision defines no bindings.
4. Add exactly one line to `.claude/decisions/INDEX.md` under `## Decisions`, in the format its
   header specifies.
5. If this decision supersedes an earlier one, set the old record's status to `Superseded by
   NNNN` and update its index line.
6. Run `/check-decisions` and report any new conflicts to the developer.
7. Summarise what you recorded and show the new record's path.

Do not implement the behaviour the decision governs until the record exists.
