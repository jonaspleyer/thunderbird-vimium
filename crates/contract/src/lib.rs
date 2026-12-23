//! # tbv-contract — the Rust ↔ WASM ↔ JS boundary contract
//!
//! This crate holds **only data types**: the serde-serialisable messages that
//! cross the wasm boundary between the JavaScript host (Thunderbird
//! MailExtension) and the Rust→wasm core. It has **no** `wasm-bindgen`, **no**
//! DOM, and **no** I/O, so both the interface side and the algorithms side can
//! depend on it and exercise it under a plain `cargo test`.
//!
//! ## The protocol (one sentence)
//!
//! The host sends normalised **[`HostEvent`]**s *in*; the core returns a
//! **`Vec<`[`CoreAction`]`>`** *out*. That is the whole boundary. The call is
//! **synchronous** (see `.claude/decisions/0007`): no `async` on the
//! per-keystroke path — the core decides locally and the host applies in one
//! step. Anything genuinely I/O-bound (storage reads, `messenger.*` queries) is
//! expressed as a [`CoreAction`] for the host to run asynchronously; its result
//! comes back later as another [`HostEvent`].
//!
//! ## Division of responsibility (agreed with the algorithms side)
//!
//! - **Key normalisation lives in the core** (`keys.rs`), so [`HostEvent::Key`]
//!   carries the *raw* `key`/`code`/modifiers straight from the DOM event — the
//!   host does no normalisation. (Agent 2, R1.)
//! - **Settings merge lives in the core** (`settings.rs`), so the host passes an
//!   opaque [`RawSettings`] blob; the typed settings struct lives in the
//!   algorithms side, not here. (Agent 2, R3.)
//! - **Element discovery lives in the host** (DOM for a message body; the
//!   DB-view model for the virtualised list — never a DOM scan, AGENTS.md §0),
//!   so the core asks for targets with [`CoreAction::RequestHintTargets`] and
//!   the host answers with [`HostEvent::HintTargets`]. (Agent 2, R2.)
//!
//! Stability: this is **v0**, co-designed with the algorithms side. Add variants
//! rather than repurposing existing ones; agree changes in conversation first.

use serde::{Deserialize, Serialize};

/// Opaque, host-assigned identifier for one hintable target within the current
/// hint round. The host mints these (e.g. a DB-view row index, or an index into
/// a discovered-elements array) and maps them back to a real element/row when it
/// receives [`CoreAction::Activate`]. The core treats them as opaque tokens.
pub type HintId = u32;

/// Keyboard modifier state for a key event. Field order matches Vimium's
/// canonical modifier ordering used when building a keystring (`a`, `c`, `m`,
/// `s`); the *normalisation* into a keystring is the core's job (Agent 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The platform "meta" key (Command on macOS, Super/Win elsewhere).
    pub meta: bool,
}

/// The UI regions we model. The menu bar is deliberately absent — it is out of
/// scope and never bound or hinted (`.claude/decisions/0004`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pane {
    /// The folder tree (left pane).
    FolderTree,
    /// The message list / thread tree (the virtualised list).
    MessageList,
    /// The single-message reading pane.
    MessagePane,
    /// A compose window body.
    Compose,
    /// Any other focusable region we don't model specifically yet.
    Other,
}

/// The editing modes of the keyboard layer (Vimium's mode set, adapted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Vim-motion navigation is active (default when focus is not editable).
    Normal,
    /// Keys pass through to Thunderbird (e.g. focus is in a text field).
    Insert,
    /// Hint labels are shown and the next keystrokes filter/select them.
    Hints,
    /// Visual / selection mode.
    Visual,
    /// Incremental find.
    Find,
}

/// Direction for a pane switch, triggered by `Ctrl-w` then `h`/`j`/`k`/`l`
/// (`.claude/decisions/0002`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Left,
    Down,
    Up,
    Right,
}

/// How a selection should move within a list. **Relative**, so the core never
/// needs to know the list's length or the current index — the host clamps to
/// bounds and applies in one step (keeps the boundary stateless and cheap; see
/// the note on [`CoreAction::MoveSelection`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    /// Move by `n` items (negative = up/earlier). A count prefix like `3j` is
    /// already folded in by the core (Agent 2, R4).
    By(i32),
    /// Jump to the first item (`gg`).
    First,
    /// Jump to the last item (`G`).
    Last,
}

/// How a pane should scroll. The host maps these onto the pane's real scroll
/// mechanics (line height, viewport, DB-view paging).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ScrollDelta {
    Lines(i32),
    /// Fractions of a viewport (0.5 = half-page, as in Vim `C-d`/`C-u`).
    Pages(f64),
    ToTop,
    ToBottom,
}

/// One hintable target the host discovered, passed to the core so it can assign
/// a label (alphabet hints) and/or score it (filter hints). `text` is the
/// element's/row's visible text (empty for non-text widgets like a
/// `toolbarbutton` with only an icon). (Agent 2, R2.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintTarget {
    pub id: HintId,
    pub text: String,
}

/// A label the host should paint over the target with the given [`HintId`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintLabel {
    pub id: HintId,
    pub label: String,
}

/// Opaque settings blob read from `browser.storage` by the host and passed
/// through untouched. The core's `settings.rs` merges it with defaults and owns
/// the typed settings struct — the host never interprets settings. (Agent 2, R3.)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawSettings(pub serde_json::Value);

/// Events the **host** sends *into* the core. This is the only input channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "v")]
pub enum HostEvent {
    /// A raw keyboard event. `key` = `KeyboardEvent.key`, `code` =
    /// `KeyboardEvent.code`, both verbatim from the DOM — the core normalises
    /// them (en-US layout handling, keystring building). (Agent 2, R1.)
    Key {
        key: String,
        code: String,
        mods: Mods,
        repeat: bool,
    },
    /// Focus moved to a region. `editable` is true when focus is in a real text
    /// input (search box, compose body, subject) — the core should drop to
    /// [`Mode::Insert`] so typing is not swallowed.
    FocusChanged { pane: Pane, editable: bool },
    /// Focus left all our modelled regions (e.g. a native dialog opened).
    Blur,
    /// The host's answer to [`CoreAction::RequestHintTargets`]: every hintable
    /// target it discovered, with visible text for filter scoring.
    HintTargets { targets: Vec<HintTarget> },
    /// Settings (re)loaded from storage; opaque blob, merged core-side.
    SettingsLoaded(RawSettings),
    /// A low-frequency timer tick (e.g. to expire a partial key sequence). The
    /// host decides whether to send these; the core treats them as optional.
    Tick,
}

/// Actions the **core** returns *out* for the host to perform. The host executes
/// them in order. Anything async (storage, `messenger.*`) is the host's to run;
/// its result, if any, returns later as a [`HostEvent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "v")]
pub enum CoreAction {
    /// Move the selection within a list pane. Relative on purpose: the host owns
    /// the list length/current index and clamps — the core stays stateless about
    /// list size (counter-proposal to an absolute-index action; see report).
    MoveSelection { pane: Pane, motion: Motion },
    /// Switch the active pane (`Ctrl-w` h/j/k/l — `.claude/decisions/0002`).
    SwitchPane { dir: Direction },
    /// Scroll a pane.
    Scroll { pane: Pane, by: ScrollDelta },
    /// Ask the host to discover hintable targets in `pane` and reply with
    /// [`HostEvent::HintTargets`]. Discovery is host-side and on demand (never an
    /// eager DOM scan — AGENTS.md §0).
    RequestHintTargets { pane: Pane },
    /// Paint these hint labels (entering/refreshing a hint round).
    ShowHints { hints: Vec<HintLabel> },
    /// Update the visible hints after a filter/prefix keystroke. `hints` is the
    /// still-matching set in order (labels may be re-assigned in filter mode);
    /// `active` is the marker that Enter would fire; `auto_activate` is `Some`
    /// when the input uniquely resolved to one hint and the host should fire it
    /// immediately. (Agent 2, R2.)
    UpdateHints {
        hints: Vec<HintLabel>,
        active: Option<HintId>,
        auto_activate: Option<HintId>,
    },
    /// Tear down the hint overlay.
    HideHints,
    /// Activate (click / open / select) the target with this id.
    Activate { target: HintId },
    /// The mode changed; the host may want to reflect it (HUD) and adjust which
    /// events it captures.
    EnterMode(Mode),
    /// Let this key fall through to Thunderbird's own handling (we consumed
    /// nothing). The host must not `preventDefault`.
    PassThrough,
    /// Nothing to do (the key was consumed but produced no visible action, e.g.
    /// a partial key sequence awaiting more input).
    Noop,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_event_roundtrips_through_json() {
        let ev = HostEvent::Key {
            key: "a".into(),
            code: "KeyA".into(),
            mods: Mods { ctrl: true, ..Default::default() },
            repeat: false,
        };
        let s = serde_json::to_string(&ev).unwrap();
        let back: HostEvent = serde_json::from_str(&s).unwrap();
        assert_eq!(ev, back);
    }

    #[test]
    fn core_action_roundtrips_through_json() {
        let actions = vec![
            CoreAction::EnterMode(Mode::Hints),
            CoreAction::RequestHintTargets { pane: Pane::MessageList },
            CoreAction::ShowHints {
                hints: vec![HintLabel { id: 1, label: "sa".into() }],
            },
            CoreAction::MoveSelection { pane: Pane::MessageList, motion: Motion::By(-3) },
            CoreAction::PassThrough,
        ];
        let s = serde_json::to_string(&actions).unwrap();
        let back: Vec<CoreAction> = serde_json::from_str(&s).unwrap();
        assert_eq!(actions, back);
    }

    #[test]
    fn raw_settings_is_opaque() {
        let raw = RawSettings(serde_json::json!({ "filterLinkHints": true, "k": 3 }));
        let s = serde_json::to_string(&raw).unwrap();
        let back: RawSettings = serde_json::from_str(&s).unwrap();
        assert_eq!(raw, back);
    }
}
