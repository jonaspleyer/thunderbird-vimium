# [0008] Interface layer = contract + bridge + plugin (serde-wasm-bindgen seam)

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (Agent 1 — interface)
- **Related:** 0001, 0005, 0006, 0007, 0009

## Context / question

How is the Rust↔WASM↔JS interface layer structured so that (a) the algorithm
crates stay pure Rust with no wasm/DOM types, (b) the wasm boundary is narrow and
fast, and (c) the boundary is decoupled from the logic it carries?

## Decision

The interface layer is **three crates** (all interface-side, Agent 1):

1. **`tbv-contract`** (`crates/contract`) — type-only, serde-only, no wasm, no
   DOM. The `HostEvent`/`CoreAction` protocol. Both sides depend on it. (See
   `0009`.)
2. **`tbv-bridge`** (`crates/bridge`) — the wasm seam. Depends only on
   `tbv-contract` (not on any algorithm crate). Provides:
   - `decode_event(JsValue) -> HostEvent` / `encode_actions(&[CoreAction]) ->
     JsValue` using **`serde-wasm-bindgen`** (structured conversion, no
     `JSON.stringify`/`parse` round-trip);
   - the `Engine` trait (`fn handle(&mut self, HostEvent) -> Vec<CoreAction>`) —
     the host-facing shape of the core;
   - `Dispatcher<E: Engine>` — drives an engine across the boundary synchronously
     (`0007`);
   - `init()` (panic hook) and `await_promise(Promise)` — the single async edge
     helper.
3. **`thunderbird-vimium-plugin`** (`crates/plugin`) — the one `cdylib` compiled
   to wasm. Holds the `#[wasm_bindgen]` `VimiumSession { new(), handleEvent() }`
   and the `probe_host_promise` async export. Depends on `tbv-bridge`,
   `tbv-contract`, and (when it lands) Agent 2's engine crate, which it **adapts**
   to `bridge::Engine`.

**Decoupling rule:** the algorithm engine does **not** implement
`bridge::Engine` itself (that would force a wasm dependency onto the pure logic).
The plugin writes a small adapter. Until Agent 2's engine lands, the plugin
carries a clearly-marked `StubEngine` so the wasm build stays verifiable.

**Why `serde-wasm-bindgen` over JSON:** every keystroke crosses the boundary;
`serde-wasm-bindgen` maps Rust↔JS values directly, skipping the UTF-8 +
stringify/parse cost `serde_json` would add at each crossing. Keeps the hot path
cheap (AGENTS.md §0, `REPORT.md` §6).

## Alternatives considered

- **Bridge depends on the algorithm crates directly** — simpler wiring, but
  couples the boundary to the logic and breaks the ownership split (`0006`).
  Rejected; the plugin does the wiring instead.
- **JSON string protocol** — trivial to debug, but a stringify/parse +
  UTF-8 cost on every keystroke. Rejected on perf.
- **One big interface crate** — rejected per `0005`; three focused crates keep
  the type-only contract shareable and the wasm seam isolated.

## Consequences

- The wasm boundary lives in exactly two crates (`bridge`, `plugin`); algorithm
  crates never see `JsValue`.
- Swapping the stub for Agent 2's engine is a one-line change in the plugin.
- `serde-wasm-bindgen`, `wasm-bindgen`, `js-sys`, `wasm-bindgen-futures`,
  `console_error_panic_hook` are interface-side dependencies and must not appear
  in algorithm crates.
