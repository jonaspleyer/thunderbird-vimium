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
- [0005] Agents may create new crates freely (even small ones) to abstract over aspects — Accepted (2026-12-23) → 0005-agents-may-create-crates-freely.md
- [0006] Virtual Cargo workspace; `crates/plugin` bundles all; interface vs. algorithms ownership split — Accepted (2026-12-23) → 0006-workspace-and-crate-ownership.md
- [0007] Synchronous event→action boundary; async supported but used only at the host I/O edge — Accepted (2026-12-23) → 0007-synchronous-boundary-async-only-at-edge.md
- [0008] Interface layer = `tbv-contract` + `tbv-bridge` + `plugin`; serde-wasm-bindgen seam, `Engine`/`Dispatcher` — Accepted (2026-12-23) → 0008-bridge-architecture-three-crates.md
- [0009] Boundary contract types (`HostEvent`/`CoreAction`), v0, co-designed with Agent 2 — Accepted (2026-12-23) → 0009-boundary-contract-types.md
- [0010] Algorithm crates are synchronous pure functions (no async/wasm in the core) — Accepted (2026-12-23) → 0010-algorithm-crates-are-synchronous.md
- [0011] Minimize dependencies; prompt the developer before adding any new one — Accepted (2026-12-23) → 0011-minimize-dependencies.md
- [0012] Log every major functional unit; debug-only, no logging code or dependency in release (default build = debug) — Accepted (2026-12-23) → 0012-debug-only-logging.md
