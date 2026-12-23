---
description: Audit the decision log for contradictions and inaccuracies (developer resolves)
---

Audit every decision record for internal inconsistencies. **You only detect and report —
you never resolve.** Every finding must be resolved by the developer (normally by ratifying a
superseding decision via `/new-decision`). See `AGENTS.md` §5.

## Procedure

1. Read **all** files in `.claude/decisions/` (every `NNNN-*.md`) and `INDEX.md`. Ignore
   `TEMPLATE.md`.
2. Build two tables from the "Key bindings defined here" sections:
   - **binding → action(s)**, keyed by `context + keys`;
   - **action → binding(s)**.
3. Check for each of the following and collect findings:

   **Key-binding conflicts**
   - The same `context + keys` mapped to two different actions (hard conflict).
   - A prefix collision: one binding is a strict prefix of another in the same context (e.g.
     `Ctrl-w` as a standalone binding vs. `Ctrl-w h` as a chord) so the first can never fire.
   - The same action bound to multiple keys in one context (report as a soft finding — may be
     intentional).

   **Scope violations**
   - Any binding or hint that targets the **menu bar** (File/Edit/View/Go/Message/Tools/Help),
     which `0004` places out of scope.
   - Any binding that collides with a reserved Thunderbird/OS accelerator the project has
     agreed not to override (note these as "verify against a real build").

   **Logical contradictions**
   - Two records that state incompatible behaviour for the same context/mode/pane.
   - A record that contradicts a foundational constraint in `AGENTS.md` (e.g. assumes a
     pure-Rust extension, contradicting `0001`).

   **Accuracy / hygiene**
   - `Related:` or "Superseded by" references pointing to a record that does not exist.
   - Status inconsistencies: `INDEX.md` line disagrees with the record's own status; a
     `Superseded by NNNN` whose successor does not actually supersede it; an `Accepted` record
     that a later record silently overrides without marking it superseded.
   - Index drift: a record with no `INDEX.md` line, or an index line with no record.
   - Statements of fact about Thunderbird APIs/versions that conflict with `REPORT.md` — flag
     for verification rather than asserting the resolution.

4. Report findings grouped by severity: **Conflicts** (must resolve), **Warnings** (should
   review), **Hygiene** (fix-ups). For each finding give: the records involved (by number),
   the exact clashing bindings/statements, and why it is a problem. Offer options but **do not
   pick one**.
5. End by asking the developer to resolve each Conflict/Warning, and remind them that the
   resolution itself becomes a decision (`/new-decision`). If nothing is found, say the log is
   consistent and state what you checked.
