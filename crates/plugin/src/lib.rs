//! # thunderbird-vimium-plugin
//!
//! The WASM bundle for the Thunderbird-Vimium add-on. This is the single crate
//! compiled to `wasm32-unknown-unknown` and loaded by the JavaScript host layer
//! (see `.claude/decisions/0001-architecture-rust-wasm-bridge.md`).
//!
//! Its job is only to **bundle and wire**: depend on the interface crate
//! ([`tbv_bridge`]) and the algorithm crate (`tbv_core`), adapt the engine to
//! [`tbv_bridge::Engine`] via [`CoreAdapter`], and expose the `#[wasm_bindgen]`
//! entry points the host calls. No feature logic lives here.
//!
//! ## Entry points the host uses
//!
//! - [`VimiumSession::new`] — construct the per-context session (one per JS
//!   realm that runs key handling: a message-display content script, a compose
//!   content script, or the Experiment-injected chrome script).
//! - [`VimiumSession::handle_event`] (JS: `handleEvent`) — the **synchronous**
//!   hot path: hand in one normalised event (a plain JS object matching
//!   `tbv_contract::HostEvent`), get back a JS array of actions
//!   (`tbv_contract::CoreAction`). No `await`, no Promise — one JS task.
//! - [`probe_host_promise`] — a capability probe proving the async edge works
//!   (JS Promise → Rust `.await` → value back to JS). Off the hot path.
//!
//! OWNER: interface side (Agent 1).

use tbv_bridge::{Dispatcher, Engine};
use tbv_contract::{CoreAction, HostEvent};
use wasm_bindgen::prelude::*;

/// The per-context session object the host constructs and drives.
///
/// Holds a [`Dispatcher`] over the [`CoreAdapter`], which wraps the pure-Rust
/// `tbv_core::Engine`. This is the whole wiring: the algorithm crate stays free
/// of any wasm dependency (decision `0008`); the adapter lives here, on the
/// interface side.
#[wasm_bindgen]
pub struct VimiumSession {
    inner: Dispatcher<CoreAdapter>,
}

#[wasm_bindgen]
impl VimiumSession {
    /// Create a session. Installs the panic hook once.
    #[wasm_bindgen(constructor)]
    pub fn new() -> VimiumSession {
        tbv_bridge::init();
        VimiumSession {
            inner: Dispatcher::new(CoreAdapter(tbv_core::Engine::new())),
        }
    }

    /// The synchronous hot path. `event` is a plain JS object shaped like
    /// `tbv_contract::HostEvent`; returns a JS array of `tbv_contract::CoreAction`.
    #[wasm_bindgen(js_name = handleEvent)]
    pub fn handle_event(&mut self, event: JsValue) -> Result<JsValue, JsValue> {
        self.inner.dispatch(event)
    }
}

impl Default for VimiumSession {
    fn default() -> Self {
        Self::new()
    }
}

/// Capability probe: demonstrates that async composes end-to-end across the
/// chain. The host calls this with a `Promise` (e.g. the Promise returned by
/// `browser.storage.local.get(...)`); wasm awaits it and hands the resolved
/// value back. Because the function is `async`, wasm-bindgen exports it as a JS
/// function that itself returns a `Promise`, so the host can `await` it.
///
/// This exists to validate the async wiring (see `.claude/decisions/0007`); real
/// I/O goes through the host, not through wasm, on normal flows.
#[wasm_bindgen]
pub async fn probe_host_promise(promise: js_sys::Promise) -> Result<JsValue, JsValue> {
    tbv_bridge::await_promise(promise).await
}

/// Adapts the pure-Rust `tbv_core::Engine` to [`tbv_bridge::Engine`].
///
/// This thin wrapper is the *only* coupling between the algorithm crate and the
/// wasm boundary. `tbv-core` deliberately does not implement `bridge::Engine`
/// itself (that would pull a wasm dependency into the pure logic — decision
/// `0008`); the adapter lives here, on the interface side.
struct CoreAdapter(tbv_core::Engine);

impl Engine for CoreAdapter {
    #[inline]
    fn handle(&mut self, event: HostEvent) -> Vec<CoreAction> {
        self.0.handle(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tbv_contract::Mode;

    // Wiring smoke test: confirms the real engine is reachable through the
    // adapter and produces the expected hint-request flow for `f` (behaviour
    // itself is covered exhaustively in tbv-core's own tests).
    #[test]
    fn adapter_drives_core_engine() {
        let mut a = CoreAdapter(tbv_core::Engine::new());
        let out = a.handle(HostEvent::Key {
            key: "f".into(),
            code: "KeyF".into(),
            mods: Default::default(),
            repeat: false,
        });
        assert!(
            out.iter().any(|x| matches!(x, CoreAction::EnterMode(Mode::Hints)))
                && out.iter().any(|x| matches!(x, CoreAction::RequestHintTargets { .. })),
            "expected hint-request flow, got {out:?}"
        );
    }
}
