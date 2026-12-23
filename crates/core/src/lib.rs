//! The Thunderbird-Vimium **engine**: the pure `HostEvent -> Vec<CoreAction>`
//! decider that ties the algorithm crates together.
//!
//! This is the crate decision `0008` calls "Agent 2's engine crate". It owns
//! the small amount of *orchestration state* a Vim-style layer needs — the
//! current mode, the focused pane, the in-progress key sequence, and (while
//! hinting) the active matcher — and routes each [`HostEvent`] to the right
//! algorithm crate:
//!
//! * [`tbv_keys`] normalises the raw key event into a key token;
//! * [`tbv_keymap`] walks the key-state trie to resolve a [`Command`];
//! * [`tbv_hints`] generates and matches hint labels;
//! * [`tbv_settings`] merges the stored settings blob.
//!
//! It emits only [`CoreAction`]s; the host performs all I/O (decision `0007`).
//! The engine is synchronous and holds no wasm/DOM types (decision `0010`), so
//! the whole decision path is exercised here under a plain `cargo test`.
//!
//! ## Mode/handler-stack model
//! This engine is the concrete realisation of Vimium's handler-stack + mode
//! model (`lib/handler_stack.js`, `content_scripts/mode*.js`). Rather than a
//! generic boxed-closure stack, it uses a direct per-mode dispatch: on the hot
//! path that avoids dynamic dispatch and allocation, which the performance
//! north star (`AGENTS.md` §0) calls for. The bubbling *discipline* is
//! preserved: Insert mode passes keys through; Normal mode consumes only mapped
//! keys/counts and otherwise passes through; Hints mode consumes hint keys.
//!
//! ## Only decided behaviours are bound
//! The default key map binds exactly the ratified behaviours: `j`/`k` list
//! motion (`0003`), `Ctrl-w` `h`/`j`/`k`/`l` pane switching (`0002`), and `f`
//! to start hints. Undecided bindings (`gg`/`G`, scrolling keys, folder-tree
//! `h`/`l`, Insert-mode entry keys, visual/find) are intentionally **absent** —
//! they are user-facing choices for the developer (see the crate's open
//! questions in the agent report), not guesses.

#![forbid(unsafe_code)]

use tbv_contract::{
    CoreAction, Direction, HintLabel, HintTarget, HostEvent, Mode, Motion, Pane, RawSettings,
};
use tbv_hints::{AlphabetHints, FilterHints, MatchOutcome};
use tbv_keymap::{KeyHandler, KeyMap, KeyResponse};
use tbv_keys::{KeyEvent, Normalizer, Platform};
use tbv_settings::Settings;

/// Log one *functional-unit* step (decision `0012`, mechanism R-A).
///
/// With the `logging` feature on (debug builds) this forwards to the `log`
/// facade at info level with target `core`; the host installs a console sink.
/// With the feature off (release builds) it expands to **nothing** — no logging
/// code is emitted and the `log` crate is not linked (decision `0012`, points 2
/// and 3). Only log values that are already used elsewhere, so the no-op
/// expansion never leaves an unused binding.
#[cfg(feature = "logging")]
macro_rules! log_step {
    ($($arg:tt)*) => { ::log::info!(target: "core", $($arg)*) };
}
#[cfg(not(feature = "logging"))]
macro_rules! log_step {
    ($($arg:tt)*) => {{}};
}

/// The engine's command vocabulary. Each variant corresponds to a ratified
/// behaviour; the key map binds key sequences to these, and [`Engine`] turns a
/// fired command into [`CoreAction`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `j` — select the next list item (`0003`).
    SelectNext,
    /// `k` — select the previous list item (`0003`).
    SelectPrev,
    /// `Ctrl-w h` — focus the pane to the left (`0002`).
    SwitchPaneLeft,
    /// `Ctrl-w j` — focus the pane below (`0002`).
    SwitchPaneDown,
    /// `Ctrl-w k` — focus the pane above (`0002`).
    SwitchPaneUp,
    /// `Ctrl-w l` — focus the pane to the right (`0002`).
    SwitchPaneRight,
    /// `f` — start hint mode.
    EnterHints,
}

/// The active hint matcher (chosen per the `filterLinkHints` setting).
enum Matcher {
    Alphabet(AlphabetHints),
    Filter(FilterHints),
}

impl Matcher {
    fn labels(&self) -> Vec<HintLabel> {
        match self {
            Matcher::Alphabet(a) => a.labels().iter().map(to_contract_label).collect(),
            Matcher::Filter(f) => f.labels().iter().map(to_contract_label).collect(),
        }
    }
    fn push(&mut self, ch: char) -> MatchOutcome {
        match self {
            Matcher::Alphabet(a) => a.push_key(ch),
            Matcher::Filter(f) => f.push_key(ch),
        }
    }
    fn pop(&mut self) -> Option<MatchOutcome> {
        match self {
            Matcher::Alphabet(a) => a.pop_key(),
            Matcher::Filter(f) => f.pop_key(),
        }
    }
    /// Whether this is the filter matcher (keeps the case of typed hint keys).
    fn is_filter(&self) -> bool {
        matches!(self, Matcher::Filter(_))
    }
}

fn to_contract_label(l: &tbv_hints::HintLabel) -> HintLabel {
    HintLabel { id: l.id, label: l.label.clone() }
}

/// The engine. Create one per host session; feed it [`HostEvent`]s.
pub struct Engine {
    settings: Settings,
    normalizer: Normalizer,
    keymap: KeyMap<Command>,
    keys: KeyHandler,
    mode: Mode,
    pane: Pane,
    matcher: Option<Matcher>,
    /// The marker `Enter` would activate, from the most recent hint outcome
    /// (filter mode only; `None` for alphabet hints or when no hints are shown).
    last_active: Option<u32>,
}

impl Default for Engine {
    fn default() -> Self {
        let settings = Settings::default();
        Engine {
            normalizer: build_normalizer(&settings),
            keymap: default_keymap(),
            keys: KeyHandler::new(),
            mode: Mode::Normal,
            pane: Pane::Other,
            matcher: None,
            last_active: None,
            settings,
        }
    }
}

impl Engine {
    /// A fresh engine with default settings and the default key bindings.
    pub fn new() -> Self {
        Self::default()
    }

    /// The current mode (for tests / introspection).
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The single boundary entry point: handle one event, return the actions
    /// the host should perform (decision `0007`/`0008`).
    pub fn handle(&mut self, event: HostEvent) -> Vec<CoreAction> {
        log_step!("recv input: {event:?} (mode {:?}, pane {:?})", self.mode, self.pane);
        match event {
            HostEvent::Key { key, code, mods, repeat } => {
                let ev = KeyEvent {
                    key,
                    code,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                    shift: mods.shift,
                    meta: mods.meta,
                    key_code: 0,
                };
                self.on_key(&ev, repeat)
            }
            HostEvent::FocusChanged { pane, editable } => self.on_focus(pane, editable),
            HostEvent::Blur => self.on_blur(),
            HostEvent::HintTargets { targets } => self.on_hint_targets(targets),
            HostEvent::SettingsLoaded(raw) => {
                self.on_settings(raw);
                Vec::new()
            }
            // Low-frequency tick: nothing to expire in the current design.
            HostEvent::Tick => Vec::new(),
        }
    }

    /// Switch to `mode`, resetting the key-sequence state, and emit the
    /// corresponding `EnterMode` action.
    fn enter_mode(&mut self, mode: Mode) -> Vec<CoreAction> {
        log_step!("enter mode: {mode:?}");
        self.mode = mode;
        self.keys.reset(0);
        vec![CoreAction::EnterMode(mode)]
    }

    fn on_key(&mut self, ev: &KeyEvent, repeat: bool) -> Vec<CoreAction> {
        match self.mode {
            Mode::Insert => {
                // In Insert mode keys reach Thunderbird; only Escape returns to
                // Normal.
                if self.normalizer.is_escape(ev) {
                    self.enter_mode(Mode::Normal)
                } else {
                    vec![CoreAction::PassThrough]
                }
            }
            Mode::Hints => self.on_key_hints(ev, repeat),
            // Normal (and, for now, Visual/Find which are not yet implemented)
            // go through the key-state machine.
            _ => self.on_key_normal(ev),
        }
    }

    fn on_key_normal(&mut self, ev: &KeyEvent) -> Vec<CoreAction> {
        let key_char = self.normalizer.key_char_string(ev);
        let is_escape = self.normalizer.is_escape(ev);
        match self.keys.on_key(&self.keymap, key_char.as_deref(), is_escape) {
            KeyResponse::Command { command, count } => self.run_command(command, count),
            // Consumed as part of a sequence/count: suppress, nothing visible.
            KeyResponse::Consumed => vec![CoreAction::Noop],
            KeyResponse::PassThrough => vec![CoreAction::PassThrough],
        }
    }

    fn run_command(&mut self, command: Command, count: Option<u32>) -> Vec<CoreAction> {
        log_step!("dispatch command: {command:?} (count {count:?})");
        let n = count.unwrap_or(1) as i32;
        match command {
            Command::SelectNext => {
                vec![CoreAction::MoveSelection { pane: self.pane, motion: Motion::By(n) }]
            }
            Command::SelectPrev => {
                vec![CoreAction::MoveSelection { pane: self.pane, motion: Motion::By(-n) }]
            }
            Command::SwitchPaneLeft => vec![CoreAction::SwitchPane { dir: Direction::Left }],
            Command::SwitchPaneDown => vec![CoreAction::SwitchPane { dir: Direction::Down }],
            Command::SwitchPaneUp => vec![CoreAction::SwitchPane { dir: Direction::Up }],
            Command::SwitchPaneRight => vec![CoreAction::SwitchPane { dir: Direction::Right }],
            Command::EnterHints => {
                self.mode = Mode::Hints;
                self.matcher = None; // built when HintTargets arrives
                vec![
                    CoreAction::EnterMode(Mode::Hints),
                    CoreAction::RequestHintTargets { pane: self.pane },
                ]
            }
        }
    }

    fn on_key_hints(&mut self, ev: &KeyEvent, repeat: bool) -> Vec<CoreAction> {
        if self.normalizer.is_escape(ev) {
            return self.exit_hints();
        }
        match ev.key.as_str() {
            "Enter" => {
                // Activate the active marker, if any (filter mode). Alphabet
                // hints have no active marker, so Enter does nothing there.
                if let Some(id) = self.active_hint() {
                    self.finish_hint_activation(id)
                } else {
                    vec![CoreAction::Noop]
                }
            }
            "Backspace" | "Delete" => match self.matcher.as_mut().and_then(Matcher::pop) {
                Some(outcome) => self.apply_hint_outcome(outcome),
                // Nothing left to pop: exit hint mode (Vimium backspace-at-empty).
                None => self.exit_hints(),
            },
            _ => {
                if repeat {
                    return vec![CoreAction::Noop];
                }
                // A hint keystroke: use the base character (no modifiers).
                let base = self.normalizer.key_char(ev);
                let mut chars = base.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => {
                        // Single character: filter mode keeps case; alphabet
                        // lower-cases (Vimium parity).
                        let is_filter =
                            self.matcher.as_ref().map(Matcher::is_filter).unwrap_or(false);
                        let ch = if is_filter {
                            c
                        } else {
                            c.to_lowercase().next().unwrap_or(c)
                        };
                        match self.matcher.as_mut().map(|m| m.push(ch)) {
                            Some(outcome) => self.apply_hint_outcome(outcome),
                            None => vec![CoreAction::Noop], // targets not yet loaded
                        }
                    }
                    // A named/multi-char key (arrows etc.): consume, no effect.
                    _ => vec![CoreAction::Noop],
                }
            }
        }
    }

    fn active_hint(&self) -> Option<u32> {
        self.last_active
    }

    fn apply_hint_outcome(&mut self, outcome: MatchOutcome) -> Vec<CoreAction> {
        match outcome {
            MatchOutcome::NoMatch => self.exit_hints(),
            MatchOutcome::Activate { id, defer } => {
                let wait = defer && self.settings.wait_for_enter_for_filtered_hints;
                if wait {
                    // Single match but the user may still be typing: show it as
                    // active and wait for Enter instead of firing.
                    self.last_active = Some(id);
                    vec![CoreAction::UpdateHints {
                        hints: vec![self.label_for(id)],
                        active: Some(id),
                        auto_activate: None,
                    }]
                } else {
                    self.finish_hint_activation(id)
                }
            }
            MatchOutcome::Matching { labels, active } => {
                self.last_active = active;
                vec![CoreAction::UpdateHints {
                    hints: labels.into_iter().map(|l| HintLabel { id: l.id, label: l.label }).collect(),
                    active,
                    auto_activate: None,
                }]
            }
        }
    }

    fn label_for(&self, id: u32) -> HintLabel {
        // Best-effort label text for a single surviving hint.
        self.matcher
            .as_ref()
            .map(Matcher::labels)
            .and_then(|ls| ls.into_iter().find(|l| l.id == id))
            .unwrap_or(HintLabel { id, label: String::new() })
    }

    fn finish_hint_activation(&mut self, id: u32) -> Vec<CoreAction> {
        log_step!("activate target: {id}");
        self.matcher = None;
        self.last_active = None;
        self.mode = Mode::Normal;
        self.keys.reset(0);
        vec![
            CoreAction::Activate { target: id },
            CoreAction::HideHints,
            CoreAction::EnterMode(Mode::Normal),
        ]
    }

    fn exit_hints(&mut self) -> Vec<CoreAction> {
        self.matcher = None;
        self.last_active = None;
        self.mode = Mode::Normal;
        self.keys.reset(0);
        vec![CoreAction::HideHints, CoreAction::EnterMode(Mode::Normal)]
    }

    fn on_hint_targets(&mut self, targets: Vec<HintTarget>) -> Vec<CoreAction> {
        if self.mode != Mode::Hints {
            // Stale answer (user already left hint mode): ignore.
            return Vec::new();
        }
        let hint_targets: Vec<tbv_hints::HintTarget> = targets
            .into_iter()
            .map(|t| tbv_hints::HintTarget { id: t.id, text: t.text })
            .collect();
        log_step!("hint targets received: {} target(s)", hint_targets.len());

        // No hintable targets: abort hint mode.
        if hint_targets.is_empty() {
            return self.exit_hints();
        }

        let matcher = if self.settings.filter_link_hints {
            FilterHints::new(&self.settings.link_hint_numbers, &hint_targets).map(Matcher::Filter)
        } else {
            AlphabetHints::new(&self.settings.link_hint_characters, &hint_targets)
                .map(Matcher::Alphabet)
        };
        match matcher {
            Ok(m) => {
                let hints = m.labels();
                self.matcher = Some(m);
                self.last_active = None;
                vec![CoreAction::ShowHints { hints }]
            }
            // Misconfigured alphabet (fewer than two chars): abort gracefully.
            Err(_) => self.exit_hints(),
        }
    }

    fn on_focus(&mut self, pane: Pane, editable: bool) -> Vec<CoreAction> {
        log_step!("focus changed: pane {pane:?}, editable {editable}");
        self.pane = pane;
        self.keys.reset(0);
        // If a hint round was open, leaving the region ends it.
        let mut actions = Vec::new();
        if self.matcher.is_some() {
            self.matcher = None;
            self.last_active = None;
            actions.push(CoreAction::HideHints);
        }
        let target = if editable { Mode::Insert } else { Mode::Normal };
        if self.mode != target {
            self.mode = target;
            actions.push(CoreAction::EnterMode(target));
        }
        actions
    }

    fn on_blur(&mut self) -> Vec<CoreAction> {
        self.keys.reset(0);
        if self.matcher.is_some() {
            return self.exit_hints();
        }
        Vec::new()
    }

    fn on_settings(&mut self, raw: RawSettings) {
        log_step!("settings loaded");
        self.settings = Settings::merge(&raw.0);
        self.normalizer = build_normalizer(&self.settings);
        // NOTE: user `keyMappings` config-text parsing (Vimium's `map`/`unmap`
        // language) is a follow-up; the default bindings are always installed.
        // See the agent report's open items.
        self.keymap = default_keymap();
        self.keys = KeyHandler::new();
    }
}

/// Build the default key map binding only ratified behaviours.
fn default_keymap() -> KeyMap<Command> {
    KeyMap::from_mappings([
        ("j", Command::SelectNext, false),
        ("k", Command::SelectPrev, false),
        ("f", Command::EnterHints, true),
        ("<c-w>h", Command::SwitchPaneLeft, true),
        ("<c-w>j", Command::SwitchPaneDown, true),
        ("<c-w>k", Command::SwitchPaneUp, true),
        ("<c-w>l", Command::SwitchPaneRight, true),
    ])
}

fn build_normalizer(settings: &Settings) -> Normalizer {
    Normalizer {
        platform: match settings.platform.as_deref() {
            Some("Mac") => Platform::Mac,
            Some("Linux") => Platform::Linux,
            Some("Windows") => Platform::Windows,
            _ => Platform::Unknown,
        },
        ignore_keyboard_layout: settings.ignore_keyboard_layout,
        use_vim_like_escape: true,
        key_remap: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tbv_contract::Mods;

    fn key(k: &str) -> HostEvent {
        HostEvent::Key {
            key: k.to_string(),
            code: String::new(),
            mods: Mods::default(),
            repeat: false,
        }
    }

    fn ctrl(k: &str) -> HostEvent {
        HostEvent::Key {
            key: k.to_string(),
            code: String::new(),
            mods: Mods { ctrl: true, ..Default::default() },
            repeat: false,
        }
    }

    fn focus_list(e: &mut Engine) {
        e.handle(HostEvent::FocusChanged { pane: Pane::MessageList, editable: false });
    }

    #[test]
    fn j_moves_selection_down_in_focused_pane() {
        let mut e = Engine::new();
        focus_list(&mut e);
        assert_eq!(
            e.handle(key("j")),
            vec![CoreAction::MoveSelection { pane: Pane::MessageList, motion: Motion::By(1) }]
        );
    }

    #[test]
    fn k_moves_selection_up() {
        let mut e = Engine::new();
        focus_list(&mut e);
        assert_eq!(
            e.handle(key("k")),
            vec![CoreAction::MoveSelection { pane: Pane::MessageList, motion: Motion::By(-1) }]
        );
    }

    #[test]
    fn count_prefix_folds_into_motion() {
        let mut e = Engine::new();
        focus_list(&mut e);
        assert_eq!(e.handle(key("3")), vec![CoreAction::Noop]);
        assert_eq!(
            e.handle(key("j")),
            vec![CoreAction::MoveSelection { pane: Pane::MessageList, motion: Motion::By(3) }]
        );
    }

    #[test]
    fn ctrl_w_h_switches_pane_left() {
        let mut e = Engine::new();
        focus_list(&mut e);
        // Ctrl-w is a prefix: consumed, no action yet.
        assert_eq!(e.handle(ctrl("w")), vec![CoreAction::Noop]);
        assert_eq!(e.handle(key("h")), vec![CoreAction::SwitchPane { dir: Direction::Left }]);
    }

    #[test]
    fn ctrl_w_all_directions() {
        let dirs = [("h", Direction::Left), ("j", Direction::Down), ("k", Direction::Up), ("l", Direction::Right)];
        for (k, dir) in dirs {
            let mut e = Engine::new();
            focus_list(&mut e);
            e.handle(ctrl("w"));
            assert_eq!(e.handle(key(k)), vec![CoreAction::SwitchPane { dir }]);
        }
    }

    #[test]
    fn unmapped_key_passes_through() {
        let mut e = Engine::new();
        focus_list(&mut e);
        assert_eq!(e.handle(key("q")), vec![CoreAction::PassThrough]);
    }

    #[test]
    fn focus_editable_enters_insert_and_passes_keys_through() {
        let mut e = Engine::new();
        let acts = e.handle(HostEvent::FocusChanged { pane: Pane::Compose, editable: true });
        assert_eq!(acts, vec![CoreAction::EnterMode(Mode::Insert)]);
        assert_eq!(e.mode(), Mode::Insert);
        // In insert mode, `j` is NOT a motion — it passes through to TB.
        assert_eq!(e.handle(key("j")), vec![CoreAction::PassThrough]);
    }

    #[test]
    fn escape_exits_insert_mode() {
        let mut e = Engine::new();
        e.handle(HostEvent::FocusChanged { pane: Pane::Compose, editable: true });
        assert_eq!(e.handle(key("Escape")), vec![CoreAction::EnterMode(Mode::Normal)]);
        assert_eq!(e.mode(), Mode::Normal);
    }

    #[test]
    fn full_alphabet_hint_flow_activates_target() {
        let mut e = Engine::new();
        focus_list(&mut e);
        // Press `f` -> enter hints + request targets.
        let acts = e.handle(key("f"));
        assert_eq!(
            acts,
            vec![
                CoreAction::EnterMode(Mode::Hints),
                CoreAction::RequestHintTargets { pane: Pane::MessageList },
            ]
        );
        assert_eq!(e.mode(), Mode::Hints);

        // Host replies with two targets.
        let targets = vec![
            HintTarget { id: 10, text: String::new() },
            HintTarget { id: 20, text: String::new() },
        ];
        let acts = e.handle(HostEvent::HintTargets { targets });
        let labels = match &acts[..] {
            [CoreAction::ShowHints { hints }] => hints.clone(),
            other => panic!("expected ShowHints, got {other:?}"),
        };
        assert_eq!(labels.len(), 2);

        // Type the full label of the second target to activate it.
        let target_label = labels.iter().find(|l| l.id == 20).unwrap().label.clone();
        let mut last = Vec::new();
        for ch in target_label.chars() {
            last = e.handle(key(&ch.to_string()));
        }
        assert_eq!(
            last,
            vec![
                CoreAction::Activate { target: 20 },
                CoreAction::HideHints,
                CoreAction::EnterMode(Mode::Normal),
            ]
        );
        assert_eq!(e.mode(), Mode::Normal);
    }

    #[test]
    fn hint_escape_exits() {
        let mut e = Engine::new();
        focus_list(&mut e);
        e.handle(key("f"));
        e.handle(HostEvent::HintTargets {
            targets: vec![HintTarget { id: 1, text: String::new() }, HintTarget { id: 2, text: String::new() }],
        });
        assert_eq!(
            e.handle(key("Escape")),
            vec![CoreAction::HideHints, CoreAction::EnterMode(Mode::Normal)]
        );
        assert_eq!(e.mode(), Mode::Normal);
    }

    #[test]
    fn hint_with_no_targets_aborts() {
        let mut e = Engine::new();
        focus_list(&mut e);
        e.handle(key("f"));
        assert_eq!(
            e.handle(HostEvent::HintTargets { targets: vec![] }),
            vec![CoreAction::HideHints, CoreAction::EnterMode(Mode::Normal)]
        );
        assert_eq!(e.mode(), Mode::Normal);
    }

    #[test]
    fn filter_hints_flow_with_text() {
        let mut e = Engine::new();
        // Switch to filter-hint mode via settings.
        e.handle(HostEvent::SettingsLoaded(RawSettings(
            serde_json::json!({ "filterLinkHints": true }),
        )));
        focus_list(&mut e);
        e.handle(key("f"));
        e.handle(HostEvent::HintTargets {
            targets: vec![
                HintTarget { id: 1, text: "Reply".into() },
                HintTarget { id: 2, text: "Archive".into() },
            ],
        });
        // Type "a" -> filters to "Archive" (unique). Default
        // waitForEnterForFilteredHints=true means it waits for Enter.
        let acts = e.handle(key("a"));
        match &acts[..] {
            [CoreAction::UpdateHints { active: Some(2), auto_activate: None, .. }] => {}
            other => panic!("expected deferred single match on id 2, got {other:?}"),
        }
        // Enter activates it.
        assert_eq!(
            e.handle(key("Enter")),
            vec![
                CoreAction::Activate { target: 2 },
                CoreAction::HideHints,
                CoreAction::EnterMode(Mode::Normal),
            ]
        );
    }

    #[test]
    fn settings_change_switches_hint_alphabet() {
        let mut e = Engine::new();
        e.handle(HostEvent::SettingsLoaded(RawSettings(
            serde_json::json!({ "linkHintCharacters": "xy" }),
        )));
        focus_list(&mut e);
        e.handle(key("f"));
        let acts = e.handle(HostEvent::HintTargets {
            targets: vec![HintTarget { id: 1, text: String::new() }, HintTarget { id: 2, text: String::new() }],
        });
        if let [CoreAction::ShowHints { hints }] = &acts[..] {
            // All labels must use only the configured alphabet.
            for l in hints {
                assert!(l.label.chars().all(|c| "xy".contains(c)), "label {} off-alphabet", l.label);
            }
        } else {
            panic!("expected ShowHints, got {acts:?}");
        }
    }

    #[test]
    fn mid_chord_root_command_still_fires() {
        // After Ctrl-w (prefix), pressing `j` alone is NOT a root command here
        // (j is a root command!) — verify Vimium's restart-at-root: `Ctrl-w`
        // then `j` should switch pane down, not select-next, because `<c-w>j`
        // is the deeper match.
        let mut e = Engine::new();
        focus_list(&mut e);
        e.handle(ctrl("w"));
        assert_eq!(e.handle(key("j")), vec![CoreAction::SwitchPane { dir: Direction::Down }]);
    }
}
