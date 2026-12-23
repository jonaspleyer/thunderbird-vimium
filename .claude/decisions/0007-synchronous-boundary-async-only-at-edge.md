# [0007] Synchronous event→action boundary; async only at the host I/O edge

- **Status:** Accepted
- **Date:** 2026-12-23
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (Agent 1 — interface)
- **Related:** 0001, 0008, 0009

## Context / question

Agent 2 (algorithms) is blocked on a definitive answer: does the Thunderbird
plugin chain support async methods end-to-end (Rust `async` → wasm → JS Promises
→ `messenger.*`), and should the core expose a **synchronous** request→response
API or an **asynchronous** one? This determines whether the ported Vimium
algorithms are `async fn` or plain `fn`, and it governs the single most
latency-sensitive path in the project (keypress → action).

## Decision

**The event→action boundary is synchronous. The core is a synchronous, pure
decider. Async is used only at the host I/O edge, never on the keystroke path.**

Evidence that async *is* supported (so this is a choice, not a limitation):

- `wasm-bindgen-futures::JsFuture::from(promise).await` turns any JS `Promise`
  into an awaitable Rust future; `#[wasm_bindgen] pub async fn` compiles to a JS
  function that returns a `Promise`, so the host can `await` a wasm-exported
  function. Verified by building `plugin::probe_host_promise` (an exported
  `async fn` taking a `js_sys::Promise`) for `wasm32-unknown-unknown`.
- Thunderbird's `messenger.*` (MailExtension) APIs are promise-based exactly
  like `browser.*`, so from Rust they are `js_sys::Promise` → `JsFuture.await`.

Why synchronous for the core nonetheless:

1. **Latency (north star, AGENTS.md §0).** A synchronous `handle(event) ->
   Vec<action>` turns a keystroke into actions inside one JS task — no `Promise`
   allocation, no microtask hop. An async core would add scheduling overhead for
   no benefit, because the core performs no I/O.
2. **No true parallelism exists to exploit.** `wasm32-unknown-unknown` is
   single-threaded; `spawn_local`/`join!` give cooperative concurrency on one
   thread, not parallelism. Real threads need SharedArrayBuffer + workers + wasm
   atomics, which are impractical in a Thunderbird extension context. So the core
   gains nothing from being async.
3. **Clean testing.** A synchronous pure core stays runnable under plain
   `cargo test` with no async runtime and no wasm.

**I/O stays at the edge.** Anything genuinely I/O-bound (reading
`browser.storage`, a `messenger.*` query) is expressed by the core as a
`CoreAction` that the **host** runs asynchronously; the result returns later as a
new `HostEvent`. The only async Rust in the codebase is the thin
`bridge::await_promise` helper and the `probe_host_promise` capability check.

## Alternatives considered

- **Async core (`async fn` throughout)** — enables awaiting `messenger.*`
  directly from Rust, but puts a microtask hop on the hot path and buys no
  parallelism on single-threaded wasm. Rejected for latency.
- **Native-threaded wasm (rayon/atomics)** — not practically available in the TB
  extension background/content/experiment contexts; large complexity and
  compatibility cost. Rejected.

## Consequences

- **Agent 2's algorithm crates are 100% synchronous and wasm-free.** No `async`,
  no `wasm-bindgen` — pure `fn`s over `tbv-contract` types.
- The host (JS) owns all async: it applies actions, runs any required
  `messenger.*`/storage calls, and feeds results back as events.
- If a future feature truly needs core-side async (none known), it must be
  raised and confined to the bridge edge, never threaded through the pure core —
  that would supersede this record.
