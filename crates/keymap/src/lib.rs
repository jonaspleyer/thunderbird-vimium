//! Key-mapping trie and the key-state machine.
//!
//! This ports two cooperating pieces of Vimium's design into pure Rust:
//!
//! * [`KeyMap`] — the nested key-to-command trie that
//!   `installKeyStateMapping` builds in `background_scripts/commands.js`. Each
//!   edge is a normalised key token (e.g. `"g"`, `"<c-a>"`); a path ending at a
//!   command leaf is a complete binding.
//! * [`KeyHandler`] — the walker from `content_scripts/mode_key_handler.js`
//!   (`KeyHandlerMode`): it tracks the in-progress key sequence, supports a
//!   numeric count prefix (`3j`), "pass keys", and Vim-style Escape handling.
//!
//! The machine is generic over the command payload `C`, so this crate knows
//! nothing about specific Thunderbird commands — the plugin binds `C` to a
//! concrete command enum. Everything here is synchronous (decisions 0007, 0010).
//!
//! # Borrow-free handler
//! [`KeyHandler`] does **not** borrow its [`KeyMap`]: it stores its frontier as
//! owned key-token paths and takes `&KeyMap` on each call. That lets an engine
//! store the map and the handler's chord state side by side and persist that
//! state across events (a chord spans several keystrokes), without a
//! self-referential borrow. Paths are at most a few tokens long, so the
//! per-key re-descent is trivially cheap.
//!
//! # Boundary note
//! The handler consumes an already-normalised key token (produced by
//! [`tbv_keys::Normalizer`]) plus a pre-computed `is_escape` flag, and returns
//! a [`KeyResponse`] telling the host whether to suppress the key and whether a
//! command fired. It performs no I/O.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::collections::HashSet;

pub use tbv_keys::parse_key_sequence;

/// A command leaf: the payload plus whether a count prefix applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf<C> {
    pub command: C,
    /// Mirrors Vimium's `noRepeat`: when true, a count prefix is ignored for
    /// this command (the fired count is always `None`).
    pub no_repeat: bool,
}

/// A trie node: either an interior branch keyed by the next key token, or a
/// terminal command. Per Vimium's legacy rule, a node is never both — once a
/// command occupies a path, deeper bindings on that path are dropped at build
/// time.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node<C> {
    Branch(Branch<C>),
    Command(Leaf<C>),
}

type Branch<C> = BTreeMap<String, Node<C>>;

/// The compiled key-mapping trie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMap<C> {
    root: Branch<C>,
}

impl<C> Default for KeyMap<C> {
    fn default() -> Self {
        KeyMap { root: Branch::new() }
    }
}

impl<C: Clone> KeyMap<C> {
    /// Build a trie from `(key_sequence, command, no_repeat)` entries, where
    /// `key_sequence` is an already-tokenised list of key tokens (e.g. from
    /// [`parse_key_sequence`]).
    ///
    /// Port of `installKeyStateMapping`'s legacy semantics: an existing command
    /// binding is **not** overwritten, and a longer binding that would pass
    /// *through* an existing command node is dropped (the command wins).
    pub fn build(entries: impl IntoIterator<Item = (Vec<String>, C, bool)>) -> Self {
        let mut root: Branch<C> = Branch::new();
        for (seq, command, no_repeat) in entries {
            if seq.is_empty() {
                continue;
            }
            insert(&mut root, &seq, command, no_repeat);
        }
        KeyMap { root }
    }

    /// Convenience builder from notation strings: each `(keys, command,
    /// no_repeat)` is parsed with [`parse_key_sequence`]. Earlier entries win
    /// (legacy "do not overwrite"), so list the bindings you want to take
    /// priority first.
    pub fn from_mappings<'s>(
        mappings: impl IntoIterator<Item = (&'s str, C, bool)>,
    ) -> Self {
        Self::build(
            mappings
                .into_iter()
                .map(|(keys, c, nr)| (parse_key_sequence(keys), c, nr)),
        )
    }

    /// Whether the trie is empty (no bindings).
    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }

    /// Follow `path` (key tokens) from the root, returning the branch reached,
    /// or `None` if the path leaves the trie or hits a command node.
    fn branch_at(&self, path: &[String]) -> Option<&Branch<C>> {
        let mut branch = &self.root;
        for key in path {
            match branch.get(key)? {
                Node::Branch(b) => branch = b,
                Node::Command(_) => return None,
            }
        }
        Some(branch)
    }
}

fn insert<C>(branch: &mut Branch<C>, seq: &[String], command: C, no_repeat: bool) {
    let (head, tail) = seq.split_first().expect("non-empty by caller");
    if tail.is_empty() {
        // Terminal position. Do not overwrite an existing binding (legacy).
        branch
            .entry(head.clone())
            .or_insert(Node::Command(Leaf { command, no_repeat }));
        return;
    }
    match branch.get_mut(head) {
        // An existing command node blocks a deeper binding on this path.
        Some(Node::Command(_)) => {}
        Some(Node::Branch(child)) => insert(child, tail, command, no_repeat),
        None => {
            let mut child = Branch::new();
            insert(&mut child, tail, command, no_repeat);
            branch.insert(head.clone(), Node::Branch(child));
        }
    }
}

/// What the host should do with a key the handler has seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyResponse<C> {
    /// A binding completed: suppress the key **and** run `command`. `count` is
    /// the numeric prefix (`None` if none was typed or the command is
    /// `no_repeat`).
    Command { command: C, count: Option<u32> },
    /// The key was consumed as part of an in-progress sequence, a count digit,
    /// or an Escape that reset a partial sequence. Suppress it; no command yet.
    Consumed,
    /// Not ours — let Thunderbird handle the key (do not suppress).
    PassThrough,
}

/// The stateful key-sequence walker for one mode. Borrow-free: pass the
/// [`KeyMap`] to each call.
#[derive(Debug, Clone)]
pub struct KeyHandler {
    /// The current frontier as key-token paths from the root, deepest-first,
    /// always ending with the empty path (the root), so any key can also begin
    /// a fresh sequence. Mirrors Vimium's `keyState`.
    key_state: Vec<Vec<String>>,
    count_prefix: u32,
    pass_keys: HashSet<String>,
}

impl Default for KeyHandler {
    fn default() -> Self {
        KeyHandler {
            key_state: vec![Vec::new()],
            count_prefix: 0,
            pass_keys: HashSet::new(),
        }
    }
}

impl KeyHandler {
    /// A fresh handler at rest.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the pass-keys: keys that pass through to Thunderbird when no sequence
    /// or count is in progress. Mirrors `setPassKeys`; resets state.
    pub fn with_pass_keys(mut self, keys: impl IntoIterator<Item = String>) -> Self {
        self.pass_keys = keys.into_iter().collect();
        self.reset(0);
        self
    }

    /// The pending count prefix (0 when none).
    pub fn count_prefix(&self) -> u32 {
        self.count_prefix
    }

    /// Whether the handler is at rest (no partial sequence, no count).
    pub fn is_at_rest(&self) -> bool {
        self.count_prefix == 0 && self.key_state.len() == 1 && self.key_state[0].is_empty()
    }

    /// Reset the sequence, keeping `count` as the new count prefix.
    pub fn reset(&mut self, count: u32) {
        self.count_prefix = count;
        self.key_state.clear();
        self.key_state.push(Vec::new());
    }

    /// Feed the next key. `key_char` is the normalised key token (or `None` for
    /// a pure modifier press / unresolvable key), and `is_escape` is the
    /// pre-computed Escape flag from [`tbv_keys::Normalizer::is_escape`].
    ///
    /// Port of `KeyHandlerMode.onKeydown`.
    pub fn on_key<C: Clone>(
        &mut self,
        map: &KeyMap<C>,
        key_char: Option<&str>,
        is_escape: bool,
    ) -> KeyResponse<C> {
        if is_escape {
            if !self.is_at_rest() {
                self.reset(0);
                return KeyResponse::Consumed;
            }
            return KeyResponse::PassThrough;
        }

        let Some(kc) = key_char else {
            // Modifier-only press: Vimium neither resets nor consumes.
            return KeyResponse::PassThrough;
        };

        if self.is_mapped_key(map, kc) {
            self.handle_key_char(map, kc)
        } else if self.is_count_key(map, kc) {
            let digit = (kc.as_bytes()[0] - b'0') as u32;
            let new_count = if self.is_sequence_at_root() {
                self.count_prefix * 10 + digit
            } else {
                digit
            };
            self.reset(new_count);
            KeyResponse::Consumed
        } else {
            // An unmapped, non-count key aborts any partial sequence and passes
            // through to Thunderbird.
            self.reset(0);
            KeyResponse::PassThrough
        }
    }

    /// Whether the sequence (ignoring the count) is at the root — i.e. no chord
    /// is in progress. Equivalent to Vimium's `keyState.length === 1`.
    fn is_sequence_at_root(&self) -> bool {
        self.key_state.len() == 1 && self.key_state[0].is_empty()
    }

    fn is_mapped_key<C: Clone>(&self, map: &KeyMap<C>, kc: &str) -> bool {
        let mapped = self
            .key_state
            .iter()
            .any(|p| map.branch_at(p).is_some_and(|b| b.contains_key(kc)));
        mapped && !self.is_pass_key(map, kc)
    }

    fn is_count_key<C: Clone>(&self, map: &KeyMap<C>, kc: &str) -> bool {
        if kc.len() != 1 {
            return false;
        }
        let b = kc.as_bytes()[0];
        let lower = if self.count_prefix > 0 { b'0' } else { b'1' };
        (lower..=b'9').contains(&b) && !self.is_pass_key(map, kc)
    }

    fn is_pass_key<C: Clone>(&self, map: &KeyMap<C>, kc: &str) -> bool {
        if self.pass_keys.is_empty() || self.count_prefix != 0 {
            return false;
        }
        // Continuation mappings: non-root frontier paths that contain `kc`.
        let has_continuation = self
            .key_state
            .iter()
            .any(|p| !p.is_empty() && map.branch_at(p).is_some_and(|b| b.contains_key(kc)));
        !has_continuation && self.pass_keys.contains(kc)
    }

    /// Advance the sequence by `kc` (known to be mapped). Port of
    /// `handleKeyChar`.
    ///
    /// The frontier is ordered deepest-first, and the **first** matching node
    /// decides (Vimium checks only `keyState[0]`): a command there fires
    /// immediately; otherwise every matching branch (plus the root) forms the
    /// new frontier.
    fn handle_key_char<C: Clone>(&mut self, map: &KeyMap<C>, kc: &str) -> KeyResponse<C> {
        // A count prefix applies only while `kc` continues the deepest current
        // branch; e.g. `7gj` behaves as `1j` once `j` leaves the `g` sub-trie.
        let deepest = &self.key_state[0];
        if !map.branch_at(deepest).is_some_and(|b| b.contains_key(kc)) {
            self.count_prefix = 0;
        }

        let mut matched_branch_paths: Vec<Vec<String>> = Vec::new();
        let mut first_match: Option<&Node<C>> = None;

        for p in &self.key_state {
            let Some(branch) = map.branch_at(p) else { continue };
            let Some(node) = branch.get(kc) else { continue };
            if first_match.is_none() {
                first_match = Some(node);
            }
            if let Node::Branch(_) = node {
                let mut np = p.clone();
                np.push(kc.to_string());
                matched_branch_paths.push(np);
            }
        }

        // The deepest (first) match decides.
        if let Some(Node::Command(leaf)) = first_match {
            let count = if leaf.no_repeat || self.count_prefix == 0 {
                None
            } else {
                Some(self.count_prefix)
            };
            let command = leaf.command.clone();
            self.reset(0);
            return KeyResponse::Command { command, count };
        }

        // Otherwise advance the frontier: matched branches, plus the root.
        matched_branch_paths.push(Vec::new());
        self.key_state = matched_branch_paths;
        KeyResponse::Consumed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Cmd {
        Next,
        Prev,
        Top,
        Bottom,
        NextTab,
        Insert,
    }

    fn default_map() -> KeyMap<Cmd> {
        KeyMap::from_mappings([
            ("j", Cmd::Next, false),
            ("k", Cmd::Prev, false),
            ("gg", Cmd::Top, true),
            ("G", Cmd::Bottom, true),
            ("gt", Cmd::NextTab, false),
            ("i", Cmd::Insert, true),
        ])
    }

    #[test]
    fn single_key_command_fires() {
        let m = default_map();
        let mut h = KeyHandler::new();
        assert_eq!(
            h.on_key(&m, Some("j"), false),
            KeyResponse::Command { command: Cmd::Next, count: None }
        );
        assert!(h.is_at_rest());
    }

    #[test]
    fn two_key_chord_fires_on_completion() {
        let m = default_map();
        let mut h = KeyHandler::new();
        assert_eq!(h.on_key(&m, Some("g"), false), KeyResponse::Consumed);
        assert!(!h.is_at_rest());
        assert_eq!(
            h.on_key(&m, Some("g"), false),
            KeyResponse::Command { command: Cmd::Top, count: None }
        );
        assert!(h.is_at_rest());
    }

    #[test]
    fn chord_branches_on_second_key() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("g"), false);
        assert_eq!(
            h.on_key(&m, Some("t"), false),
            KeyResponse::Command { command: Cmd::NextTab, count: None }
        );
    }

    #[test]
    fn count_prefix_applies_to_repeatable_command() {
        let m = default_map();
        let mut h = KeyHandler::new();
        assert_eq!(h.on_key(&m, Some("3"), false), KeyResponse::Consumed);
        assert_eq!(h.count_prefix(), 3);
        assert_eq!(
            h.on_key(&m, Some("j"), false),
            KeyResponse::Command { command: Cmd::Next, count: Some(3) }
        );
    }

    #[test]
    fn multi_digit_count() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("1"), false);
        h.on_key(&m, Some("2"), false);
        assert_eq!(h.count_prefix(), 12);
        assert_eq!(
            h.on_key(&m, Some("k"), false),
            KeyResponse::Command { command: Cmd::Prev, count: Some(12) }
        );
    }

    #[test]
    fn leading_zero_is_not_a_count() {
        let m = default_map();
        let mut h = KeyHandler::new();
        assert_eq!(h.on_key(&m, Some("0"), false), KeyResponse::PassThrough);
        assert_eq!(h.count_prefix(), 0);
        h.on_key(&m, Some("1"), false);
        h.on_key(&m, Some("0"), false);
        assert_eq!(h.count_prefix(), 10);
    }

    #[test]
    fn no_repeat_command_drops_count() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("5"), false);
        assert_eq!(
            h.on_key(&m, Some("G"), false),
            KeyResponse::Command { command: Cmd::Bottom, count: None }
        );
    }

    #[test]
    fn unmapped_key_aborts_sequence_and_passes_through() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("g"), false);
        assert!(!h.is_at_rest());
        assert_eq!(h.on_key(&m, Some("x"), false), KeyResponse::PassThrough);
        assert!(h.is_at_rest());
    }

    #[test]
    fn escape_resets_partial_sequence_then_passes_through() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("g"), false);
        assert_eq!(h.on_key(&m, None, true), KeyResponse::Consumed);
        assert!(h.is_at_rest());
        assert_eq!(h.on_key(&m, None, true), KeyResponse::PassThrough);
    }

    #[test]
    fn escape_resets_count() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("4"), false);
        assert_eq!(h.on_key(&m, None, true), KeyResponse::Consumed);
        assert_eq!(h.count_prefix(), 0);
    }

    #[test]
    fn modifier_only_press_passes_through_without_reset() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("g"), false);
        assert_eq!(h.on_key(&m, None, false), KeyResponse::PassThrough);
        assert!(!h.is_at_rest());
        assert_eq!(
            h.on_key(&m, Some("g"), false),
            KeyResponse::Command { command: Cmd::Top, count: None }
        );
    }

    #[test]
    fn legacy_command_blocks_deeper_binding() {
        let m = KeyMap::from_mappings([
            ("g", Cmd::Top, true),
            ("gg", Cmd::Bottom, true),
        ]);
        let mut h = KeyHandler::new();
        assert_eq!(
            h.on_key(&m, Some("g"), false),
            KeyResponse::Command { command: Cmd::Top, count: None }
        );
    }

    #[test]
    fn single_key_command_fires_even_mid_chord_via_root() {
        // `g` starts a chord; `k` does not continue it, but `k` is a root
        // command, so it fires (frontier always includes the root).
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("g"), false);
        assert_eq!(
            h.on_key(&m, Some("k"), false),
            KeyResponse::Command { command: Cmd::Prev, count: None }
        );
        assert!(h.is_at_rest());
    }

    #[test]
    fn pass_keys_pass_through_at_rest_but_not_mid_chord() {
        let m = default_map();
        let mut h = KeyHandler::new().with_pass_keys(["t".to_string()]);
        assert_eq!(h.on_key(&m, Some("t"), false), KeyResponse::PassThrough);
        h.on_key(&m, Some("g"), false);
        assert_eq!(
            h.on_key(&m, Some("t"), false),
            KeyResponse::Command { command: Cmd::NextTab, count: None }
        );
    }

    #[test]
    fn modified_key_binding() {
        let m = KeyMap::from_mappings([("<c-d>", Cmd::Next, false)]);
        let mut h = KeyHandler::new();
        assert_eq!(
            h.on_key(&m, Some("<c-d>"), false),
            KeyResponse::Command { command: Cmd::Next, count: None }
        );
    }

    #[test]
    fn chord_with_prefix_count_then_wrong_key_passes_through() {
        let m = default_map();
        let mut h = KeyHandler::new();
        h.on_key(&m, Some("2"), false);
        h.on_key(&m, Some("g"), false);
        assert_eq!(h.on_key(&m, Some("x"), false), KeyResponse::PassThrough);
        assert!(h.is_at_rest());
    }
}
