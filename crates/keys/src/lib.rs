//! Key normalisation and key-sequence parsing.
//!
//! This is a Rust port of the pure logic in Vimium's `lib/keyboard_utils.js`
//! (turning a keyboard event into a normalised "key notation" string such as
//! `a`, `A`, `<c-a>`, `<space>`, `left`) and of `parseKeySequence` from
//! `background_scripts/commands.js` (splitting a key-notation string like
//! `<c-a>bc` into the tokens `["<c-a>", "b", "c"]`).
//!
//! # Boundary note
//! The JS host sends the **raw** event fields ([`KeyEvent`]) — it does *not*
//! normalise. Normalisation lives here so the layout translation, modifier
//! ordering and special-key tables have one tested home (AGENTS.md §3). The
//! output string is the unit the key-state machine (`tbv-keymap`) matches on.
//!
//! No DOM, no I/O, no wasm (decisions 0006, 0007).

#![forbid(unsafe_code)]

use std::collections::HashMap;

/// The host OS, needed because Vimium treats `Alt` on macOS specially (option
/// produces symbols, so we fall back to `event.code`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Platform {
    Mac,
    Linux,
    Windows,
    #[default]
    Unknown,
}

/// A raw keyboard event as forwarded by the host. Field names mirror the DOM
/// `KeyboardEvent` so the host adapter is a trivial 1:1 copy.
#[derive(Debug, Clone, Default)]
pub struct KeyEvent {
    /// `event.key` (e.g. `"a"`, `"A"`, `"ArrowDown"`, `"Escape"`, `" "`).
    pub key: String,
    /// `event.code` (e.g. `"KeyA"`, `"Digit1"`, `"Numpad5"`). May be empty.
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// `event.keyCode`; `229` marks an IME composition event (not a real
    /// Escape). Only consulted by [`Normalizer::is_escape`].
    pub key_code: u32,
}

impl KeyEvent {
    /// Convenience constructor for a plain printable/named key with no
    /// modifiers. Mostly for tests and host adapters.
    pub fn key(key: &str) -> Self {
        KeyEvent { key: key.to_string(), ..Default::default() }
    }
}

/// Normalises [`KeyEvent`]s into Vimium key-notation strings. Holds the small
/// amount of configuration the normalisation depends on, so it is cheap to
/// construct once per settings-load and reuse on the (synchronous) hot path.
#[derive(Debug, Clone)]
pub struct Normalizer {
    pub platform: Platform,
    /// Mirrors the `ignoreKeyboardLayout` setting: when true we always trust
    /// `event.key` instead of mapping `event.code` through the en-US table.
    pub ignore_keyboard_layout: bool,
    /// When true, `<c-[>` is also treated as Escape (Vim default). Derived from
    /// the key mappings by `tbv-keymap`.
    pub use_vim_like_escape: bool,
    /// User key remaps (`mapKeyRegistry`): a produced key-notation string is
    /// replaced by its mapping, if present. Empty by default.
    pub key_remap: HashMap<String, String>,
}

impl Default for Normalizer {
    fn default() -> Self {
        Normalizer {
            platform: Platform::default(),
            ignore_keyboard_layout: false,
            use_vim_like_escape: true,
            key_remap: HashMap::new(),
        }
    }
}

impl Normalizer {
    /// Port of `KeyboardUtils.getKeyChar`: resolve the base character of the
    /// event (no modifiers applied), returning an empty string for pure
    /// modifier presses or unresolvable events.
    pub fn key_char(&self, ev: &KeyEvent) -> String {
        // canUseEventKey: trust event.key unless the layout is being ignored,
        // or we're on a Mac with Alt held (option yields symbols — use code).
        let can_use_event_key =
            !(self.ignore_keyboard_layout || (self.platform == Platform::Mac && ev.alt));

        // Fall back to event.key when we're trusting the layout, when there is
        // no code, or for the numpad (which we can't faithfully emulate from
        // code); otherwise derive the character from the physical code.
        let mut key: String = if can_use_event_key
            || ev.code.is_empty()
            || ev.code.starts_with("Numpad")
        {
            ev.key.clone()
        } else {
            // Derive from the physical code via the en-US table.
            let mut k = ev.code.clone();
            if let Some(rest) = k.strip_prefix("Key") {
                k = rest.to_string();
            }
            if let Some([lower, upper]) = en_us_translation(&k) {
                k = if ev.shift { upper.to_string() } else { lower.to_string() };
            } else if k.chars().count() == 1 && !ev.shift {
                k = k.to_lowercase();
            }
            k
        };

        if key.is_empty() {
            return String::new();
        }
        if let Some(named) = key_name(&key) {
            return named.to_string();
        }
        if is_modifier_key(&key) {
            return String::new();
        }
        if key.chars().count() == 1 {
            return key;
        }
        key = key.to_lowercase();
        key
    }

    /// Port of `KeyboardUtils.getKeyCharString`: the full notation including
    /// modifiers, e.g. `A`, `<c-a>`, `<a-c-left>`, `<space>`. Returns `None`
    /// for pure modifier presses / unresolvable events. Applies user remaps.
    pub fn key_char_string(&self, ev: &KeyEvent) -> Option<String> {
        let mut key_char = self.key_char(ev);
        if key_char.is_empty() {
            return None;
        }

        // Shift uppercases a single printable character.
        if ev.shift && key_char.chars().count() == 1 {
            key_char = key_char.to_uppercase();
        }

        // Modifiers in alphabetical order: a, c, m, s (matches Commands
        // normalisation). Shift is only emitted as a modifier for multi-char
        // keys (for single chars it is folded into the uppercase form above).
        let mut out = String::new();
        if ev.alt {
            out.push_str("a-");
        }
        if ev.ctrl {
            out.push_str("c-");
        }
        if ev.meta {
            out.push_str("m-");
        }
        if ev.shift && key_char.chars().count() > 1 {
            out.push_str("s-");
        }
        out.push_str(&key_char);

        // Wrap in <> if it is more than a bare single character.
        let mut result = if out.chars().count() > 1 { format!("<{out}>") } else { out };

        if let Some(mapped) = self.key_remap.get(&result) {
            result = mapped.clone();
        }
        Some(result)
    }

    /// Port of `KeyboardUtils.isEscape`.
    pub fn is_escape(&self, ev: &KeyEvent) -> bool {
        (ev.key == "Escape" && ev.key_code != 229)
            || (self.use_vim_like_escape
                && self.key_char_string(ev).as_deref() == Some("<c-[>"))
    }

    /// Port of `KeyboardUtils.isPrintable`: a single-character notation string.
    pub fn is_printable(&self, ev: &KeyEvent) -> bool {
        matches!(self.key_char_string(ev), Some(s) if s.chars().count() == 1)
    }
}

/// Port of `KeyboardUtils.isBackspace`.
pub fn is_backspace(ev: &KeyEvent) -> bool {
    ev.key == "Backspace" || ev.key == "Delete"
}

/// Port of `KeyboardUtils.isModifier` (operates on `event.key`).
pub fn is_modifier(ev: &KeyEvent) -> bool {
    is_modifier_key(&ev.key)
}

fn is_modifier_key(key: &str) -> bool {
    matches!(key, "Control" | "Shift" | "Alt" | "OS" | "AltGraph" | "Meta")
}

/// `KeyboardUtils.keyNames`: DOM `event.key` names Vimium renames.
fn key_name(key: &str) -> Option<&'static str> {
    Some(match key {
        "ArrowLeft" => "left",
        "ArrowUp" => "up",
        "ArrowRight" => "right",
        "ArrowDown" => "down",
        " " => "space",
        "\n" => "enter",
        _ => return None,
    })
}

/// `KeyboardUtils.enUsTranslations`: physical `event.code` (with the `Key`
/// prefix already stripped) to its `[unshifted, shifted]` en-US characters.
fn en_us_translation(code: &str) -> Option<[&'static str; 2]> {
    Some(match code {
        "Backquote" => ["`", "~"],
        "Minus" => ["-", "_"],
        "Equal" => ["=", "+"],
        "Backslash" => ["\\", "|"],
        "IntlBackslash" => ["\\", "|"],
        "BracketLeft" => ["[", "{"],
        "BracketRight" => ["]", "}"],
        "Semicolon" => [";", ":"],
        "Quote" => ["'", "\""],
        "Comma" => [",", "<"],
        "Period" => [".", ">"],
        "Slash" => ["/", "?"],
        "Space" => [" ", " "],
        "Digit1" => ["1", "!"],
        "Digit2" => ["2", "@"],
        "Digit3" => ["3", "#"],
        "Digit4" => ["4", "$"],
        "Digit5" => ["5", "%"],
        "Digit6" => ["6", "^"],
        "Digit7" => ["7", "&"],
        "Digit8" => ["8", "*"],
        "Digit9" => ["9", "("],
        "Digit0" => ["0", ")"],
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Key-sequence parsing (port of KeyMappingsParser.parseKeySequence).
// ---------------------------------------------------------------------------

/// Parse a key-notation string into its sequence of key tokens.
///
/// Port of `parseKeySequence`: `"<c-a>bc"` -> `["<c-a>", "b", "c"]`,
/// `"<Space><c-A>b"` -> `["<space>", "<c-A>", "b"]`. Modifiers inside a `<...>`
/// token are lower-cased and sorted; a named/multi-char key inside is
/// lower-cased, a single character keeps its case.
pub fn parse_key_sequence(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = key;
    loop {
        if rest.is_empty() {
            return out;
        }
        if let Some((token, tail)) = parse_special_key(rest) {
            out.push(token);
            rest = tail;
        } else {
            // Take one char (by Unicode scalar, matching JS `key[0]`).
            let mut it = rest.char_indices();
            let (_, first) = it.next().unwrap();
            let next_idx = it.next().map(|(i, _)| i).unwrap_or(rest.len());
            out.push(first.to_string());
            rest = &rest[next_idx..];
        }
    }
}

/// If `s` begins with a `<...>` special-key token, return the normalised token
/// and the remaining string. Mirrors the `specialKeyRegexp` branch.
///
/// Grammar (case-insensitive): `<` then either a *named key* (`[a-z][a-z0-9]+`,
/// two+ chars) or a *modified key* (one or more `[a-z]-` modifiers followed by
/// a single char or a named key), then `>`.
fn parse_special_key(s: &str) -> Option<(String, &str)> {
    let inner_start = s.strip_prefix('<')?;
    let close = inner_start.find('>')?;
    let inner = &inner_start[..close];
    let tail = &inner_start[close + 1..];
    if inner.is_empty() {
        return None;
    }

    // Split into dash-separated parts: all but the last are modifiers.
    let parts: Vec<&str> = inner.split('-').collect();
    let adjusted_len = parts.len().max(1);
    let modifier_parts = &parts[..adjusted_len - 1];
    let key_char_part = parts[adjusted_len - 1];

    // Validate: every modifier must be a single ASCII letter.
    for m in modifier_parts {
        if m.chars().count() != 1 || !m.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
    }
    // Validate the key char: either a single char, or a named key
    // (letter followed by one+ alphanumerics, i.e. two+ chars total).
    let is_single = key_char_part.chars().count() == 1;
    let is_named = {
        let mut chars = key_char_part.chars();
        match chars.next() {
            Some(c0) if c0.is_ascii_alphabetic() => {
                key_char_part.chars().count() >= 2
                    && chars.all(|c| c.is_ascii_alphanumeric())
            }
            _ => false,
        }
    };
    if !(is_single || is_named) {
        return None;
    }

    // Normalise the key char: single char keeps case, multi-char lower-cased.
    let key_char = if is_single {
        key_char_part.to_string()
    } else {
        key_char_part.to_lowercase()
    };

    // Lower-case and sort the modifiers.
    let mut mods: Vec<String> = modifier_parts.iter().map(|m| m.to_lowercase()).collect();
    mods.sort();

    let mut token_inner = mods.join("-");
    if !token_inner.is_empty() {
        token_inner.push('-');
    }
    token_inner.push_str(&key_char);
    Some((format!("<{token_inner}>"), tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: &str) -> KeyEvent {
        KeyEvent::key(key)
    }

    #[test]
    fn plain_letter() {
        let n = Normalizer::default();
        assert_eq!(n.key_char_string(&ev("a")).as_deref(), Some("a"));
    }

    #[test]
    fn shifted_letter_uppercases_without_modifier_wrap() {
        let n = Normalizer::default();
        let e = KeyEvent { key: "A".into(), shift: true, ..Default::default() };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("A"));
    }

    #[test]
    fn ctrl_letter_wrapped() {
        let n = Normalizer::default();
        let e = KeyEvent { key: "a".into(), ctrl: true, ..Default::default() };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<c-a>"));
    }

    #[test]
    fn modifier_order_is_alphabetical() {
        let n = Normalizer::default();
        // Alt + Ctrl + Meta on a down arrow (multi-char key, so shift would be
        // "s-"): check the a,c,m ordering.
        let e = KeyEvent {
            key: "ArrowDown".into(),
            alt: true,
            ctrl: true,
            meta: true,
            ..Default::default()
        };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<a-c-m-down>"));
    }

    #[test]
    fn shift_on_named_key_emits_s_modifier() {
        let n = Normalizer::default();
        let e = KeyEvent { key: "ArrowUp".into(), shift: true, ..Default::default() };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<s-up>"));
    }

    #[test]
    fn space_and_named_keys() {
        let n = Normalizer::default();
        assert_eq!(n.key_char_string(&ev(" ")).as_deref(), Some("<space>"));
        // Named keys are always wrapped in <> (Vimium notation): a bare arrow
        // is "<left>", so it round-trips through parse_key_sequence as a token.
        assert_eq!(n.key_char_string(&ev("ArrowLeft")).as_deref(), Some("<left>"));
    }

    #[test]
    fn pure_modifier_press_is_none() {
        let n = Normalizer::default();
        let e = KeyEvent { key: "Control".into(), ctrl: true, ..Default::default() };
        assert_eq!(n.key_char_string(&e), None);
        assert!(is_modifier(&e));
    }

    #[test]
    fn ignore_layout_uses_physical_code() {
        // `ignoreKeyboardLayout = true` means "ignore the layout-dependent
        // event.key and use the PHYSICAL key position (event.code)". So a
        // Dvorak user pressing the physical QWERTY-Y position (code KeyY)
        // normalises to "y" regardless of what event.key reports.
        let n = Normalizer { ignore_keyboard_layout: true, ..Default::default() };
        let e = KeyEvent { key: "z".into(), code: "KeyY".into(), ..Default::default() };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("y"));
    }

    #[test]
    fn code_path_maps_physical_key_when_layout_respected() {
        // On Mac with Alt held, canUseEventKey is false, so we derive from code.
        let n = Normalizer { platform: Platform::Mac, ..Default::default() };
        let e = KeyEvent {
            key: "ç".into(), // option+c on a Mac yields ç as event.key
            code: "KeyC".into(),
            alt: true,
            ..Default::default()
        };
        // Should map code KeyC -> "c", with the alt modifier -> <a-c>.
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<a-c>"));
    }

    #[test]
    fn code_path_digit_shift_translation() {
        // Force code derivation via Mac+alt. Shift+Digit1 via code -> "!".
        let n = Normalizer { platform: Platform::Mac, ..Default::default() };
        let e = KeyEvent {
            key: "¡".into(),
            code: "Digit1".into(),
            alt: true,
            shift: true,
            ..Default::default()
        };
        // code Digit1 shifted -> "!", plus alt + shift(single char folds into
        // the char, so no s-) -> <a-!>.
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<a-!>"));
    }

    #[test]
    fn escape_detection() {
        let n = Normalizer::default();
        assert!(n.is_escape(&ev("Escape")));
        // IME composition (keyCode 229) is not a real escape.
        let ime = KeyEvent { key: "Escape".into(), key_code: 229, ..Default::default() };
        assert!(!n.is_escape(&ime));
        // <c-[> maps to escape when vim-like escape is on.
        let cbracket = KeyEvent { key: "[".into(), ctrl: true, ..Default::default() };
        assert!(n.is_escape(&cbracket));
    }

    #[test]
    fn escape_cbracket_off_when_disabled() {
        let n = Normalizer { use_vim_like_escape: false, ..Default::default() };
        let cbracket = KeyEvent { key: "[".into(), ctrl: true, ..Default::default() };
        assert!(!n.is_escape(&cbracket));
    }

    #[test]
    fn remap_applies() {
        let mut remap = HashMap::new();
        remap.insert("<c-a>".to_string(), "<c-x>".to_string());
        let n = Normalizer { key_remap: remap, ..Default::default() };
        let e = KeyEvent { key: "a".into(), ctrl: true, ..Default::default() };
        assert_eq!(n.key_char_string(&e).as_deref(), Some("<c-x>"));
    }

    // ---- parse_key_sequence ----

    #[test]
    fn parse_plain_chars() {
        assert_eq!(parse_key_sequence("abc"), vec!["a", "b", "c"]);
    }

    #[test]
    fn parse_special_then_chars() {
        assert_eq!(parse_key_sequence("<c-a>bc"), vec!["<c-a>", "b", "c"]);
    }

    #[test]
    fn parse_named_key() {
        assert_eq!(parse_key_sequence("<space>g"), vec!["<space>", "g"]);
    }

    #[test]
    fn parse_sorts_and_lowercases_modifiers() {
        // "<C-A>" -> modifier lowercased to "c", key char "A" keeps case.
        assert_eq!(parse_key_sequence("<C-A>"), vec!["<c-A>"]);
        // Multiple modifiers get sorted: "<m-c-a>" -> "<c-m-a>".
        assert_eq!(parse_key_sequence("<m-c-a>"), vec!["<c-m-a>"]);
    }

    #[test]
    fn parse_mixed_sequence() {
        assert_eq!(
            parse_key_sequence("<Space><c-A>b"),
            vec!["<space>", "<c-A>", "b"]
        );
    }

    #[test]
    fn parse_lone_angle_is_literal_chars() {
        // A '<' that doesn't open a valid token is treated as a literal char.
        assert_eq!(parse_key_sequence("a<b"), vec!["a", "<", "b"]);
    }

    #[test]
    fn roundtrip_normalize_then_parse() {
        // A normalised ctrl-a should parse back to a single token.
        let n = Normalizer::default();
        let e = KeyEvent { key: "a".into(), ctrl: true, ..Default::default() };
        let s = n.key_char_string(&e).unwrap();
        assert_eq!(parse_key_sequence(&s), vec![s]);
    }
}
