# [0012] Log every major functional unit; debug-only, zero-cost in release

- **Status:** Accepted (policy) — implementation *mechanism* pending developer selection
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (Opus 4.8), main session
- **Related:** 0001 (two-realm architecture), 0007 (sync boundary), 0010 (pure core), 0011 (minimize deps); AGENTS.md §0 (performance north star)

## Context / question

We need observability while developing the add-on, but performance is the north star
(AGENTS.md §0) and logging sits on the input hot path, so the **release build must pay zero
cost** — ideally the log calls are not even emitted. The project spans two runtimes (the
Rust→wasm core and the JS host), and "debug vs release build" means something different in
each, so the gating must be defined per realm. The pure-core constraint (0010) means the core
may not touch `console`/DOM directly; it must log through a sink the host installs.

## Decision

1. **What is logged:** every *major functional unit* emits a concise, one-line step at its
   boundary — e.g. "receive input", "dispatch command", "enter/leave mode", "request hint
   targets", "show/update/clear overlay", "discover targets", "activate target", "settings
   loaded". This is **not** every function: leaf/sub-function detail is not logged. The leaf
   algorithm crates (`keys`, `keymap`, `hints`, `geometry`) stay silent; logging lives at the
   **engine (`tbv-core`)** boundary and at **host** boundaries (DOM discovery, overlay
   rendering, action application).

2. **When it is enabled:** logging is enabled in **debug** builds and **absent** in
   **release** builds. **Release builds must not emit any logging code at all** — the log
   statements are compiled/stripped out, not merely skipped by a runtime check, so that no
   logging code and no log strings remain in the release artifact (zero cost on the hot path).

3. **No logging dependency in release.** Any logging crate or logging dependency used must be
   **excluded from the release dependency graph** — declared as an *optional* dependency
   enabled only in debug (e.g. behind a feature that is off in release), so a release build
   links no logging code whatsoever. A mechanism that adds no dependency satisfies this
   trivially.

4. **Default build is debug.** `build.sh` defaults to the debug profile; shipping a release
   build is an explicit opt-in.

5. **Gating is tied to build flavour in each realm:** the Rust core via the build profile
   (`debug_assertions`) or a log-level feature; the JS host via a build-injected flag set by
   `build.sh`. Both realms funnel through one format (`[tbv] <unit>: <msg>`) so core and host
   logs read as a single coherent stream (the core's sink is the host's log function).

6. **Mechanism (selected 2026-12-23): R-A + J-B (for now).**
   - **Rust core — R-A:** use the `log` crate as the logging facade. Per point 3, `log` is an
     *optional* dependency enabled only by a **non-default `logging` feature**; the facade
     calls go through a thin `log_step!` macro that is `#[cfg(feature = "logging")]` — it
     expands to `log::info!(target: "core", …)` with the feature on and to **nothing** without,
     so release emits no logging code and does not link `log`. The wasm entry side
     (`tbv-bridge`) installs a tiny hand-written `log::Log` sink that forwards to the JS
     `console` (no extra logger crate, to respect `0011`). Choosing R-A is the developer's
     `0011` approval of the `log` crate.
   - **JS host — J-B (for now):** the host JS adds **no** step logging of its own; every step
     log originates in the Rust core and reaches the console through the installed sink. This
     is a deliberate, developer-accepted deferral: the host-side functional units named in
     point 1 (e.g. overlay rendering, target discovery) are **not logged yet**, so point 1's
     coverage is core-side only until host logging is added (likely J-A later). This is a
     known scope limit, not a contradiction of point 1.
   - **Build flavour:** `build.sh` defaults to the **debug** profile and passes
     `--features logging`; a `--release` / `TBV_RELEASE=1` opt-in builds the optimised,
     logging-free artifact. CI's release workflow builds with `--release`, so every shipped
     `.xpi` contains no logging code and no `log` dependency.

### Key bindings defined here (if any)

None.

## Alternatives considered

- **Always-on logging (no gating).** Rejected: violates §0 — per-keystroke logging crosses the
  wasm boundary and taxes the hot path.
- **J-B (core-originated logging only).** Rejected: host-only functional units (overlay
  rendering, DOM discovery) would go unlogged, contradicting decision point (1).
- **Gate on a runtime setting instead of build flavour.** Rejected for the hot path: a runtime
  flag leaves the log calls and their string formatting compiled into release.

## Consequences

- `build.sh` default flips from `--release` to the debug profile, with an explicit
  `--release`/env opt-in; the script prints which flavour it built.
- **Perf caveat:** debug wasm is larger and slower (no optimization, overflow checks,
  `wasm-opt` skipped) and is **not representative of real latency** — benchmarks and the
  shipped `.xpi` must use the release build.
- A tiny logging surface is added to `tbv-core` (a sink registration point) and to the host
  (a `tbvLog` wrapper); the core stays pure and testable (tests install a collecting sink).
- Whether a new dependency is introduced depends on the mechanism chosen (R-A adds `log`;
  R-B/R-C/J-A add none) — any dependency still needs 0011 approval.
