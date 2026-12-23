# Decision ledger

This ledger is imported by `CLAUDE.md`, so it is loaded into every new Claude session. It is
the index of all ratified project decisions. **One line per decision.** Before implementing
anything a decision governs, open and read its full record file — the line here is only a
pointer.

Format (keep it to one line each):
`- [NNNN] <imperative one-line summary> — <status> (<date>) → 0NNNN-slug.md`

Statuses: `Accepted` · `Accepted (pending confirmation)` · `Superseded by NNNN` · `Rejected`.

Add a new line with `/new-decision`. Audit the whole list with `/check-decisions`.

## Decisions

- [0001] Build a Rust→wasm core driven by a JS WebExtension/Experiment host (no pure-Rust extension) — Accepted (2026-12-23) → 0001-architecture-rust-wasm-bridge.md
- [0002] Switch panes with `Ctrl-w` then `h`/`j`/`k`/`l` (Vim window motions) — Accepted (2026-12-23) → 0002-pane-switching-ctrl-w-hjkl.md
- [0003] `j`/`k` move within the mail list and the folder list — Accepted (2026-12-23) → 0003-vim-motions-in-lists.md
- [0004] The top menu bar (File/Edit/View/…) is out of scope — never bound or hinted — Accepted (2026-12-23) → 0004-menu-bar-out-of-scope.md
