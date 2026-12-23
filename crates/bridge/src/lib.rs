//! # tbv-bridge — the Rust ↔ WASM ↔ JS boundary glue
//!
//! This crate is the thin, performance-critical seam between the JavaScript
//! host (the Thunderbird MailExtension) and the pure-Rust core. It does three
//! jobs and nothing else:
//!
//! 1. **Translate the boundary** — turn a host-sent `JsValue` into a
//!    [`contract::HostEvent`] and a `Vec<`[`contract::CoreAction`]`>` back into a
//!    `JsValue`, using `serde-wasm-bindgen` (structured clone, **no** JSON string
//!    round-trip — see the perf note below).
//! 2. **Define the core's shape** — the [`Engine`] trait. The algorithms side
//!    does not implement this directly (it must not depend on wasm); instead
//!    `crates/plugin` adapts the algorithm engine to it. [`Dispatcher`] drives an
//!    `Engine` across the boundary.
//! 3. **Provide the async edge** — [`await_promise`] lets Rust `await` a JS
//!    Promise (e.g. `browser.storage.local.get`, a `messenger.*` query). This is
//!    the *only* async in the system and it lives here at the edge, never on the
//!    per-keystroke path (`.claude/decisions/0007`).
//!
//! ## Why synchronous dispatch (performance)
//!
//! [`Dispatcher::dispatch`] is a **synchronous** call: decode → `engine.handle`
//! → encode. No `Promise` is allocated and no microtask hop happens on the hot
//! path, so a keystroke turns into actions within a single JS task. Async is
//! reserved for genuinely I/O-bound work the host runs *after* it applies the
//! actions. See AGENTS.md §0 and `REPORT.md` §6.
//!
//! ## Why `serde-wasm-bindgen` and not JSON
//!
//! `serde-wasm-bindgen` maps Rust values to/from JS values via the structured
//! representation directly, skipping the `JSON.stringify`/`JSON.parse` +
//! UTF-8 (de)serialisation that `serde_json` would add at every crossing. One
//! keystroke is one small object in, a small array out — keep it cheap.

use tbv_contract::{CoreAction, HostEvent};
use wasm_bindgen::prelude::*;

pub use tbv_contract as contract;

/// The host-facing shape of the core: one synchronous call from a normalised
/// event to the list of actions to perform.
///
/// The algorithms side does **not** implement this (it stays free of wasm
/// dependencies). `crates/plugin` writes a small adapter from the algorithm
/// engine's own API to this trait. Keeping the trait here means the boundary
/// never leaks into the pure logic.
pub trait Engine {
    /// Handle one event and return the actions to perform, in order.
    ///
    /// Must be fast and must not block — it runs on the UI hot path.
    fn handle(&mut self, event: HostEvent) -> Vec<CoreAction>;
}

/// Decode a host-sent `JsValue` into a [`HostEvent`].
#[inline]
pub fn decode_event(value: JsValue) -> Result<HostEvent, JsValue> {
    serde_wasm_bindgen::from_value(value).map_err(JsValue::from)
}

/// Encode the core's actions into a `JsValue` (a JS array) for the host.
#[inline]
pub fn encode_actions(actions: &[CoreAction]) -> Result<JsValue, JsValue> {
    // `Serializer::json_compatible` would force plain objects; we deliberately
    // use the default (Map-free, plain objects for structs) serializer, which is
    // the fastest round-trip for our `#[serde(tag, content)]` enums.
    serde_wasm_bindgen::to_value(actions).map_err(JsValue::from)
}

/// Install the panic hook so a Rust panic surfaces as a readable console error
/// instead of an opaque `unreachable`. Call once at module init. Cheap and
/// idempotent enough to call from each session constructor.
///
/// In debug builds (the `logging` feature) it also installs the console sink for
/// the `log` facade (decision `0012`, mechanism R-A); in release neither the
/// sink nor the `log` dependency is present.
pub fn init() {
    console_error_panic_hook::set_once();
    #[cfg(feature = "logging")]
    logging::install();
}

/// Debug-only console sink for the `log` facade (decision `0012`). The whole
/// module — and the `log` dependency — is compiled out of release builds.
#[cfg(feature = "logging")]
mod logging {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        // Hand-written binding to `console.log`, so we need no `web-sys` or
        // logger crate (0011): one tiny import, nothing linked in release.
        #[wasm_bindgen(js_namespace = console, js_name = log)]
        fn console_log(message: &str);
    }

    struct ConsoleLogger;

    impl log::Log for ConsoleLogger {
        fn enabled(&self, _metadata: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            // Shared format `[tbv] <unit>: <msg>` (decision 0012): the record's
            // target is the unit (e.g. "core"), its args the step message.
            console_log(&format!("[tbv] {}: {}", record.target(), record.args()));
        }
        fn flush(&self) {}
    }

    static LOGGER: ConsoleLogger = ConsoleLogger;

    /// Install the console logger once; later calls are no-ops.
    pub fn install() {
        if log::set_logger(&LOGGER).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
}

/// Drives an [`Engine`] across the wasm boundary. The concrete
/// `#[wasm_bindgen]` session type in `crates/plugin` holds one of these and
/// forwards to [`Dispatcher::dispatch`]; keeping the generic here (wasm-bindgen
/// cannot export a generic type) lets the plugin stay a few lines.
pub struct Dispatcher<E: Engine> {
    engine: E,
}

impl<E: Engine> Dispatcher<E> {
    pub fn new(engine: E) -> Self {
        Self { engine }
    }

    /// The synchronous hot path: decode one host event, run the engine, encode
    /// the resulting actions. Returns a JS array of actions.
    #[inline]
    pub fn dispatch(&mut self, event: JsValue) -> Result<JsValue, JsValue> {
        let event = decode_event(event)?;
        let actions = self.engine.handle(event);
        encode_actions(&actions)
    }

    /// Escape hatch for when the host already holds a decoded event (tests,
    /// or a host that pre-parses). Pure Rust, no boundary cost.
    #[inline]
    pub fn dispatch_typed(&mut self, event: HostEvent) -> Vec<CoreAction> {
        self.engine.handle(event)
    }

    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }
}

/// Await a JS `Promise` from Rust and get its resolved value (or rejection).
///
/// This is the proof-of-wiring that async composes end-to-end:
/// `JS Promise → wasm-bindgen-futures::JsFuture → Rust .await`. The host hands a
/// Promise (e.g. `browser.storage.local.get(...)`, a `messenger.messages.*`
/// query) to a wasm-exported `async fn`, which forwards it here. **Only use this
/// off the keystroke hot path** — awaiting yields to the microtask queue.
pub async fn await_promise(promise: js_sys::Promise) -> Result<JsValue, JsValue> {
    wasm_bindgen_futures::JsFuture::from(promise).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tbv_contract::{Mode, Pane};

    struct Echo;
    impl Engine for Echo {
        fn handle(&mut self, event: HostEvent) -> Vec<CoreAction> {
            match event {
                HostEvent::Key { .. } => vec![CoreAction::EnterMode(Mode::Hints)],
                HostEvent::FocusChanged { pane, .. } => {
                    vec![CoreAction::RequestHintTargets { pane }]
                }
                _ => vec![CoreAction::Noop],
            }
        }
    }

    // The boundary (serde-wasm-bindgen) only runs under wasm; here we verify the
    // typed dispatch path that both sides share.
    #[test]
    fn dispatcher_runs_engine_typed() {
        let mut d = Dispatcher::new(Echo);
        let out = d.dispatch_typed(HostEvent::FocusChanged {
            pane: Pane::FolderTree,
            editable: false,
        });
        assert_eq!(out, vec![CoreAction::RequestHintTargets { pane: Pane::FolderTree }]);
    }
}
