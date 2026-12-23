//! Typed settings schema and merge-over-defaults.
//!
//! A Rust port of the data half of Vimium's `lib/settings.js`: the default
//! option values and the rule that a user's stored value overrides the default
//! (`Object.assign(structuredClone(defaults), stored)`).
//!
//! The option set is **trimmed to what this project's core uses**. Vimium's
//! browser-only options (search engines, vomnibar, new-tab page, exclusion
//! rules, update notifications, …) are irrelevant to a mail client and are
//! omitted.
//!
//! # Boundary note
//! The host reads extension storage and hands the core an opaque blob
//! (`contract::RawSettings`, a `serde_json::Value`). [`Settings::merge`] turns
//! that blob into this typed form, which stays inside the core (decision 0009
//! R3) and never crosses the wasm boundary.
//!
//! Pure, synchronous, no DOM, no wasm (decisions 0006, 0010).

#![forbid(unsafe_code)]

use serde_json::Value;

/// The subset of Vimium settings the Thunderbird-Vimium core consumes.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Pixels scrolled per discrete scroll keypress (`scrollStepSize`).
    pub scroll_step_size: i32,
    /// Whether scrolling animates (`smoothScroll`).
    pub smooth_scroll: bool,
    /// The alphabet for [`crate`](tbv_hints)-style alphabet hints
    /// (`linkHintCharacters`).
    pub link_hint_characters: String,
    /// The character set for filter-mode hint numbers (`linkHintNumbers`).
    pub link_hint_numbers: String,
    /// Use filter-by-text hints instead of alphabet hints (`filterLinkHints`).
    pub filter_link_hints: bool,
    /// Map physical key positions instead of the layout-dependent character
    /// (`ignoreKeyboardLayout`).
    pub ignore_keyboard_layout: bool,
    /// In filter mode, wait for `Enter` before activating a single text match
    /// (`waitForEnterForFilteredHints`).
    pub wait_for_enter_for_filtered_hints: bool,
    /// The user's raw key-mapping configuration text (`keyMappings`).
    pub key_mappings: String,
    /// Host-reported platform string (`"Mac"`, `"Linux"`, `"Windows"`), if the
    /// host injected it into the blob. Not a Vimium setting; used to configure
    /// key normalisation. `None` means unknown.
    pub platform: Option<String>,
}

impl Default for Settings {
    /// The default option values, mirroring Vimium's `defaultOptions`.
    fn default() -> Self {
        Settings {
            scroll_step_size: 60,
            smooth_scroll: true,
            link_hint_characters: "sadfjklewcmpgh".to_string(),
            link_hint_numbers: "0123456789".to_string(),
            filter_link_hints: false,
            ignore_keyboard_layout: false,
            wait_for_enter_for_filtered_hints: true,
            key_mappings: String::new(),
            platform: None,
        }
    }
}

impl Settings {
    /// Merge a stored settings blob over the defaults. Unknown keys are ignored;
    /// a key with the wrong JSON type keeps the default (defensive — a corrupt
    /// stored value must never panic the core).
    pub fn merge(raw: &Value) -> Settings {
        let mut s = Settings::default();
        let Value::Object(map) = raw else {
            return s;
        };
        if let Some(v) = map.get("scrollStepSize").and_then(as_i32) {
            s.scroll_step_size = v;
        }
        if let Some(v) = map.get("smoothScroll").and_then(Value::as_bool) {
            s.smooth_scroll = v;
        }
        if let Some(v) = map.get("linkHintCharacters").and_then(Value::as_str) {
            s.link_hint_characters = v.to_string();
        }
        if let Some(v) = map.get("linkHintNumbers").and_then(Value::as_str) {
            s.link_hint_numbers = v.to_string();
        }
        if let Some(v) = map.get("filterLinkHints").and_then(Value::as_bool) {
            s.filter_link_hints = v;
        }
        if let Some(v) = map.get("ignoreKeyboardLayout").and_then(Value::as_bool) {
            s.ignore_keyboard_layout = v;
        }
        if let Some(v) = map.get("waitForEnterForFilteredHints").and_then(Value::as_bool) {
            s.wait_for_enter_for_filtered_hints = v;
        }
        if let Some(v) = map.get("keyMappings").and_then(Value::as_str) {
            s.key_mappings = v.to_string();
        }
        if let Some(v) = map.get("platform").and_then(Value::as_str) {
            s.platform = Some(v.to_string());
        }
        s
    }
}

/// Read a JSON number as `i32` (accepts integer-valued floats too).
fn as_i32(v: &Value) -> Option<i32> {
    if let Some(i) = v.as_i64() {
        return i32::try_from(i).ok();
    }
    let f = v.as_f64()?;
    if f.fract() == 0.0 && f >= i32::MIN as f64 && f <= i32::MAX as f64 {
        Some(f as i32)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_match_vimium() {
        let d = Settings::default();
        assert_eq!(d.scroll_step_size, 60);
        assert!(d.smooth_scroll);
        assert_eq!(d.link_hint_characters, "sadfjklewcmpgh");
        assert_eq!(d.link_hint_numbers, "0123456789");
        assert!(!d.filter_link_hints);
        assert!(!d.ignore_keyboard_layout);
        assert!(d.wait_for_enter_for_filtered_hints);
    }

    #[test]
    fn empty_blob_yields_defaults() {
        assert_eq!(Settings::merge(&json!({})), Settings::default());
    }

    #[test]
    fn non_object_blob_yields_defaults() {
        assert_eq!(Settings::merge(&json!("garbage")), Settings::default());
        assert_eq!(Settings::merge(&Value::Null), Settings::default());
    }

    #[test]
    fn user_values_override() {
        let raw = json!({
            "scrollStepSize": 120,
            "smoothScroll": false,
            "linkHintCharacters": "asdf",
            "filterLinkHints": true,
            "ignoreKeyboardLayout": true,
            "keyMappings": "map j scrollDown",
            "platform": "Mac"
        });
        let s = Settings::merge(&raw);
        assert_eq!(s.scroll_step_size, 120);
        assert!(!s.smooth_scroll);
        assert_eq!(s.link_hint_characters, "asdf");
        assert!(s.filter_link_hints);
        assert!(s.ignore_keyboard_layout);
        assert_eq!(s.key_mappings, "map j scrollDown");
        assert_eq!(s.platform.as_deref(), Some("Mac"));
        // Untouched keys keep defaults.
        assert_eq!(s.link_hint_numbers, "0123456789");
        assert!(s.wait_for_enter_for_filtered_hints);
    }

    #[test]
    fn wrong_type_keeps_default() {
        // A corrupt stored value must not panic and must not clobber the default.
        let raw = json!({ "scrollStepSize": "not a number", "smoothScroll": 3 });
        let s = Settings::merge(&raw);
        assert_eq!(s.scroll_step_size, 60);
        assert!(s.smooth_scroll);
    }

    #[test]
    fn integer_valued_float_is_accepted() {
        let s = Settings::merge(&json!({ "scrollStepSize": 80.0 }));
        assert_eq!(s.scroll_step_size, 80);
    }
}
