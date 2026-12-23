# [0010] Algorithm crates are synchronous pure functions (no async/wasm in the core)

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** Technical decision made jointly by the two development agents (interface +
  algorithms) within their mandate (`AGENTS.md` §8). It flows directly from the developer's
  performance north star (`AGENTS.md` §0) and architecture decision `0001`; surfaced to the
  developer for awareness in the final report. Not a user-facing behavioural choice.
- **Drafted by:** Claude (Agent 2 — algorithms), confirmed with Claude (Agent 1 — interface).
- **Related:** 0001, 0006, 0007 (the synchronous event→action boundary / async-only-at-edge
  decision this complements, from the interface side)

## Context / question

The developer asked whether the algorithms could be made **async** so independent blocks run
**in parallel**. This required (a) confirming whether the Thunderbird plugin chain supports
async end-to-end, and (b) deciding whether the pure-Rust algorithm crates should be written
as `async` or `sync`. Decision `0007` records the interface-side conclusion (synchronous
event→action boundary; async supported but used only at the host I/O edge). This record is the
**algorithms-side** counterpart and documents the parallelism investigation in full.

## Decision

**All algorithm crates are synchronous pure functions. There is no `async` and no
`wasm-bindgen` in the algorithm (core) crates.**

Findings that drive this (async support verified by Agent 1, the interface owner):

1. **Async IS fully supported** across the chain: Rust `async fn` → wasm (via
   `wasm-bindgen-futures`), JS `Promise`, and the promise-based `messenger.*` MailExtension
   APIs compose cleanly (`JsFuture::from(promise).await`). So async was a real option, not a
   technical impossibility.
2. **But `wasm32-unknown-unknown` is single-threaded.** `spawn_local` / `join!` give
   *cooperative concurrency on one thread*, **not parallel execution**. True threads would
   require `SharedArrayBuffer` + web workers + wasm atomics, which are not practically
   available in a Thunderbird extension background context. **So "run blocks in parallel" is
   not achievable here** — there is no parallelism to gain from making pure logic async.
3. **The core does no I/O.** Per `0001`/`0007`, the architecture is a *synchronous
   request→response* model: the host sends one normalised `HostEvent` in; the core returns a
   `Vec<CoreAction>` synchronously; the host performs all I/O (async `messenger.*` calls) and
   feeds results back as a follow-up `HostEvent`. A pure decider that touches no I/O has
   nothing to `await`.
4. **The per-keystroke hot path must stay sync** (`AGENTS.md` §0, `REPORT.md` §6). Making it
   async would allocate a `Promise` and hop the microtask queue on every keystroke — pure
   added latency for zero benefit.

Therefore the algorithm crates expose plain synchronous functions and remain unit-testable
under `cargo test` on the host target with no wasm dependency. If a genuinely I/O-bound need
ever appears, it is exposed only at the interface-side bridge edge (Agent 1, per `0007`),
never threaded through the pure core.

## Alternatives considered

- **Async algorithm crates with `spawn_local`/`join!`** — gives only cooperative concurrency
  (no parallelism) on single-threaded wasm, adds `Promise`/microtask overhead on the hot
  path, and makes the crates harder to test. Rejected: slower and more complex for no gain.
- **Multi-threaded wasm (`wasm-bindgen-rayon`, SharedArrayBuffer + workers)** — the only route
  to real parallelism, but not practically available in a TB extension context and a major
  complexity/perf trap. Rejected.

## Consequences

- Agent 2's crates (`tbv-keys`, `tbv-keymap`, `tbv-handler-stack`, `tbv-hints`,
  `tbv-settings`, `tbv-geometry`, `tbv-scroll`) are all synchronous and have no async/wasm
  dependencies.
- The core↔host boundary is the synchronous `fn handle(&mut self, HostEvent) -> Vec<CoreAction>`
  entry point (lives in the interface side / plugin crate, per `0007`/`0008`).
- Any future I/O-bound work is the interface side's concern and is wrapped at its bridge edge,
  not inside the algorithm crates.
- If the developer rejects the sync model and wants async in the core, this record (and `0007`)
  must be superseded before code is restructured.
