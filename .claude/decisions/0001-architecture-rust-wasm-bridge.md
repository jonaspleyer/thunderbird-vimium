# [0001] Rust→wasm core with a JavaScript WebExtension/Experiment host

- **Status:** Accepted
- **Date:** 2026-12-23 (confirmed by the developer 2026-12-23)
- **Decider:** the developer (Jonas)
- **Drafted by:** Claude (initial scaffolding session)
- **Related:** —

## Context / question

The developer wants the add-on written "in Rust". However, Thunderbird (Gecko) loads only
JavaScript/HTML/CSS add-ons; there is no mechanism to load a Rust binary as an extension, and
the main-window chrome is only reachable through a privileged WebExtension Experiment (see
`REPORT.md` §3). So "in Rust" needs a concrete, buildable meaning.

## Decision

The project is structured as two layers:

1. **Rust core, compiled to WebAssembly** (`core/`) — holds all pure logic: key-sequence
   parsing, the mode/handler-stack state machine, hint-label generation and matching, command
   dispatch, and the settings model. It performs no I/O and never touches the DOM.
2. **JavaScript host** (`host/`) — the actual MailExtension/`.xpi`: manifest, background
   script, a privileged **Experiment** that injects into `messenger.xhtml` for chrome-UI
   access, content/compose scripts for non-chrome targets, element discovery/activation,
   keyboard capture, and overlay rendering. It loads and drives the wasm module.

The two communicate through a **narrow, serde-serialisable message protocol**: the host sends
normalised events in; the core returns a list of actions to perform. Wasm-boundary crossings
are kept minimal (performance — `REPORT.md` §6).

The developer has **confirmed** the WebAssembly nature of the project: the Rust core is
compiled to wasm and driven by the JS host, as described above.

## Alternatives considered

- **Pure-Rust extension** — impossible; Gecko cannot load it. Rejected on technical grounds.
- **JS-only (no Rust)** — buildable and simpler, but contradicts the stated goal of writing it
  in Rust and forgoes Rust's strengths for the state machine. Not chosen.
- **Rust compiled to a native messaging host** — a separate native process spoken to over
  native messaging; heavier to install, worse latency, no benefit for this logic. Not chosen.

## Consequences

- Build tooling needs `wasm-bindgen`/`wasm-pack`; `host/pkg/` is generated and git-ignored.
- The clickable-element and rendering logic stays in JS and must be extended to XUL widgets.
- The Rust core stays testable under plain `cargo test`; keep `wasm_bindgen` at the edges.
- Chrome-UI reach depends on an Experiment, which is version-fragile across Thunderbird releases.
