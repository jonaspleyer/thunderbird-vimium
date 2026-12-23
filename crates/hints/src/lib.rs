//! Hint label generation and incremental matching.
//!
//! This ports the *logic* half of Vimium's `content_scripts/link_hints.js` —
//! the two "marker matchers" — into pure Rust:
//!
//! * [`AlphabetHints`] (Vimium's `AlphabetHints`, the default): generates a set
//!   of scattered, prefix-free labels over a character alphabet and matches a
//!   typed prefix against them.
//! * [`FilterHints`] (Vimium's `FilterHints`): labels hints with numbers and
//!   lets the user *filter by the link text*, re-numbering the surviving hints
//!   on every keystroke and tracking an "active" marker that `Enter` fires.
//!
//! What is deliberately **not** here: finding which elements are hintable and
//! drawing the overlay markers. Those touch the DOM/XUL and live in the JS host
//! (AGENTS.md §3). This crate is handed a list of [`HintTarget`]s (id + visible
//! text) and returns label assignments and [`MatchOutcome`]s.
//!
//! Pure, synchronous, no DOM, no wasm (decisions 0006, 0010).

#![forbid(unsafe_code)]

/// A hintable target discovered by the host: a stable `id` and its visible
/// `text` (used by [`FilterHints`]; may be empty for icon-only widgets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintTarget {
    pub id: u32,
    pub text: String,
}

/// A label assigned to a target: what the host should render on the marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintLabel {
    pub id: u32,
    pub label: String,
}

/// The result of feeding a keystroke to a matcher.
#[derive(Debug, Clone, PartialEq)]
pub enum MatchOutcome {
    /// Nothing matches the current input — the host should exit hint mode
    /// (Vimium's `deactivateMode`).
    NoMatch,
    /// Exactly one hint matches — activate it (Vimium's `activateLink`).
    /// `defer` mirrors `userMightOverType`: in filter mode the user may still
    /// be typing link text, so the host may wait for `Enter` instead of firing
    /// immediately (the `waitForEnterForFilteredHints` setting).
    Activate { id: u32, defer: bool },
    /// Several hints remain. `labels` is the surviving set with their *current*
    /// labels (re-numbered in filter mode); `active` is the marker `Enter`
    /// would fire (filter mode only; `None` for alphabet hints).
    Matching { labels: Vec<HintLabel>, active: Option<u32> },
}

/// Error constructing a matcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintError {
    /// The configured alphabet/number set has fewer than two characters, so
    /// unique multi-character labels cannot be generated (every label would be
    /// a prefix of another).
    AlphabetTooSmall,
}

// ===========================================================================
// AlphabetHints
// ===========================================================================

/// The default matcher: scattered, prefix-free alphabetic labels matched by
/// typed prefix.
#[derive(Debug, Clone)]
pub struct AlphabetHints {
    chars: Vec<char>,
    /// `id` in the order targets were supplied, paired with its fixed label.
    labels: Vec<HintLabel>,
    /// The keys typed so far (`hintKeystrokeQueue`).
    queue: String,
}

impl AlphabetHints {
    /// Build labels for `targets` using `link_hint_characters` (e.g.
    /// `"sadfjklewcmpgh"`). Errors if the alphabet has fewer than two chars.
    pub fn new(link_hint_characters: &str, targets: &[HintTarget]) -> Result<Self, HintError> {
        let chars: Vec<char> = link_hint_characters.chars().collect();
        if chars.len() <= 1 {
            return Err(HintError::AlphabetTooSmall);
        }
        let strings = hint_strings(&chars, targets.len());
        let labels = targets
            .iter()
            .zip(strings)
            .map(|(t, label)| HintLabel { id: t.id, label })
            .collect();
        Ok(AlphabetHints { chars, labels, queue: String::new() })
    }

    /// The initial labels, for the host's first `ShowHints`.
    pub fn labels(&self) -> &[HintLabel] {
        &self.labels
    }

    /// The characters making up the alphabet (useful for the host to know which
    /// keys are "hint keys").
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// Feed a typed character (`pushKeyChar` + `getMatchingHints`).
    pub fn push_key(&mut self, ch: char) -> MatchOutcome {
        self.queue.push(ch);
        self.matching()
    }

    /// Remove the last typed character (`popKeyChar`). Returns `None` if there
    /// was nothing to pop (the host should then exit hint mode, matching
    /// Vimium's backspace-at-empty behaviour).
    pub fn pop_key(&mut self) -> Option<MatchOutcome> {
        self.queue.pop()?;
        Some(self.matching())
    }

    fn matching(&self) -> MatchOutcome {
        let matched: Vec<HintLabel> = self
            .labels
            .iter()
            .filter(|l| l.label.starts_with(&self.queue))
            .cloned()
            .collect();
        classify(matched, None, false)
    }
}

/// Port of `AlphabetHints.hintStrings`: generate `count` scattered, prefix-free
/// labels over `chars`.
fn hint_strings(chars: &[char], count: usize) -> Vec<String> {
    // Build a breadth-first k-ary tree of strings, consuming interior nodes via
    // `offset` so that only leaves (which are prefix-free) remain.
    let mut hints: Vec<String> = vec![String::new()];
    let mut offset = 0usize;
    while (hints.len() - offset) < count || hints.len() == 1 {
        let hint = hints[offset].clone();
        offset += 1;
        for &ch in chars {
            let mut s = String::with_capacity(hint.len() + 1);
            s.push(ch);
            s.push_str(&hint);
            hints.push(s);
        }
    }
    let end = (offset + count).min(hints.len());
    let mut slice: Vec<String> = hints[offset..end].to_vec();
    // Scatter: sort, then reverse each string's characters (so the varying
    // leading character spreads short/long labels evenly) — matches Vimium.
    slice.sort();
    slice
        .into_iter()
        .map(|s| s.chars().rev().collect())
        .collect()
}

// ===========================================================================
// FilterHints
// ===========================================================================

/// The filter matcher: numeric labels plus fuzzy filtering by link text.
#[derive(Debug, Clone)]
pub struct FilterHints {
    number_chars: Vec<char>,
    /// Targets in original order, each with its pre-split link words and a
    /// stable creation index (1-based, like Vimium's `stableSortCount`).
    targets: Vec<FilterTarget>,
    /// Typed hint-number characters (`hintKeystrokeQueue`).
    hint_queue: String,
    /// Typed link-text characters (`linkTextKeystrokeQueue`).
    text_queue: String,
}

#[derive(Debug, Clone)]
struct FilterTarget {
    id: u32,
    text: String,
    link_words: Vec<String>,
    stable: u32,
}

impl FilterHints {
    /// Build with `link_hint_numbers` (e.g. `"0123456789"`). Errors if fewer
    /// than two characters.
    pub fn new(link_hint_numbers: &str, targets: &[HintTarget]) -> Result<Self, HintError> {
        let number_chars: Vec<char> = link_hint_numbers.to_uppercase().chars().collect();
        if number_chars.len() <= 1 {
            return Err(HintError::AlphabetTooSmall);
        }
        let targets = targets
            .iter()
            .enumerate()
            .map(|(i, t)| FilterTarget {
                id: t.id,
                text: t.text.clone(),
                link_words: split_words(&t.text.to_lowercase(), &number_chars)
                    .into_iter()
                    .filter(|w| !w.is_empty())
                    .collect(),
                stable: (i + 1) as u32,
            })
            .collect();
        Ok(FilterHints {
            number_chars,
            targets,
            hint_queue: String::new(),
            text_queue: String::new(),
        })
    }

    /// Initial labels (ordered/numbered as the first match pass sees them).
    pub fn labels(&self) -> Vec<HintLabel> {
        match self.matching() {
            MatchOutcome::Matching { labels, .. } => labels,
            MatchOutcome::Activate { id, .. } => {
                // Single target: still give it a label for the initial render.
                vec![HintLabel { id, label: self.generate_hint_string(1) }]
            }
            MatchOutcome::NoMatch => Vec::new(),
        }
    }

    /// Feed a typed character. Port of `FilterHints.pushKeyChar`: a number char
    /// extends the hint filter; other printable text extends the text filter
    /// (and resets the number filter, since hints get re-numbered).
    pub fn push_key(&mut self, ch: char) -> MatchOutcome {
        let upper = ch.to_uppercase().next().unwrap_or(ch);
        if self.number_chars.contains(&upper) && self.number_chars.contains(&ch) {
            // `ch` is a hint-number character as typed.
            self.hint_queue.push(ch);
        } else if ch.is_uppercase() && self.numbers_are_letters() {
            // Ambiguous: an upper-case letter when the "numbers" are letters —
            // ignore (Vimium drops it to avoid hint/text collisions).
        } else if ch == ' ' || !self.is_separator(ch) {
            // A text character (or space): reset the hint filter, extend text.
            self.hint_queue.clear();
            self.text_queue.extend(ch.to_lowercase());
        }
        self.matching()
    }

    /// Remove the last typed character (`popKeyChar`): pops the hint filter
    /// first, then the text filter. `None` when both are empty (host exits).
    pub fn pop_key(&mut self) -> Option<MatchOutcome> {
        if self.hint_queue.pop().is_some() || self.text_queue.pop().is_some() {
            Some(self.matching())
        } else {
            None
        }
    }

    fn numbers_are_letters(&self) -> bool {
        // True when the number set contains letters (upper != lower).
        self.number_chars.iter().any(|c| c.is_alphabetic())
    }

    fn is_separator(&self, ch: char) -> bool {
        is_word_separator(ch, &self.number_chars)
    }

    /// Port of `FilterHints.generateHintString`: base-N numbering (1-based).
    fn generate_hint_string(&self, mut n: u32) -> String {
        let base = self.number_chars.len() as u32;
        let mut out = Vec::new();
        while n > 0 {
            out.push(self.number_chars[(n % base) as usize]);
            n /= base;
        }
        out.iter().rev().collect()
    }

    /// Port of `getMatchingHints` (+ `filterLinkHints`, `scoreLinkHint`).
    fn matching(&self) -> MatchOutcome {
        let search = self.text_queue.clone();
        let search_words = split_words(&search.trim().to_lowercase(), &self.number_chars);

        // Score + filter.
        let mut scored: Vec<(f64, &FilterTarget)> = self
            .targets
            .iter()
            .map(|t| (score_link(&search_words, &t.link_words, t.text.chars().count()), t))
            .filter(|(score, _)| self.text_queue.is_empty() || *score > 0.0)
            .collect();

        // Sort: score desc, tie-break by stable index desc (Vimium parity).
        scored.sort_by(|a, b| {
            if a.0 == b.0 {
                b.1.stable.cmp(&a.1.stable)
            } else {
                b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal)
            }
        });

        // Re-number the survivors, then keep those whose number starts with the
        // typed hint filter.
        let match_string = &self.hint_queue;
        let labelled: Vec<HintLabel> = scored
            .iter()
            .enumerate()
            .map(|(i, (_, t))| HintLabel {
                id: t.id,
                label: self.generate_hint_string((i + 1) as u32),
            })
            .filter(|l| l.label.starts_with(match_string))
            .collect();

        let user_might_over_type = self.hint_queue.is_empty() && !self.text_queue.is_empty();
        let active = labelled.first().map(|l| l.id);
        classify(labelled, active, user_might_over_type)
    }
}

/// Shared classification of a surviving label set into a [`MatchOutcome`],
/// mirroring `updateKeyState`'s length-0 / length-1 / length-N branches.
fn classify(mut matched: Vec<HintLabel>, active: Option<u32>, defer: bool) -> MatchOutcome {
    match matched.len() {
        0 => MatchOutcome::NoMatch,
        1 => MatchOutcome::Activate { id: matched.remove(0).id, defer },
        _ => MatchOutcome::Matching { labels: matched, active },
    }
}

// ---------------------------------------------------------------------------
// Scoring + word splitting (port of scoreLinkHint and the splitRegexp).
// ---------------------------------------------------------------------------

/// Port of `scoreLinkHint`. Returns 0 for a non-match; higher is better;
/// `NEG_INFINITY` for text-less links (so they sort last), matching Vimium's
/// `Math.max()` of an empty list.
fn score_link(search_words: &[String], link_words: &[String], link_text_len: usize) -> f64 {
    if search_words.is_empty() {
        return 0.0;
    }
    let mut per_search = Vec::with_capacity(search_words.len());
    for sw in search_words {
        let mut best = f64::NEG_INFINITY;
        for (idx, lw) in link_words.iter().enumerate() {
            let s = match lw.find(sw.as_str()) {
                None => 0.0,
                Some(0) if sw.len() == lw.len() => {
                    if idx == 0 { 8.0 } else { 4.0 } // whole-word match
                }
                Some(0) => {
                    if idx == 0 { 6.0 } else { 2.0 } // start-of-word match
                }
                Some(_) => 1.0, // mid-word match
            };
            if s > best {
                best = s;
            }
        }
        per_search.push(best);
    }
    if per_search.contains(&0.0) {
        return 0.0;
    }
    let sum: f64 = per_search.iter().sum();
    let len = if link_text_len == 0 { 100.0 } else { link_text_len as f64 };
    sum / (1.0 + len).ln()
}

/// Whether `ch` is a word separator for filter-mode splitting: any non-word
/// character (JS `\W`, i.e. not `[A-Za-z0-9_]`) or any configured hint-number
/// character.
fn is_word_separator(ch: char, number_chars: &[char]) -> bool {
    let is_word = ch.is_ascii_alphanumeric() || ch == '_';
    !is_word || number_chars.contains(&ch)
}

/// JS-style split of `s` on maximal runs of separators, preserving the empty
/// strings JS produces at the boundaries (mirrors `String.split(regex)` where
/// the regex matches one-or-more separators). `"".split()` yields `[""]`.
fn split_words(s: &str, number_chars: &[char]) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut pending_delim = false;
    for ch in s.chars() {
        if is_word_separator(ch, number_chars) {
            if !pending_delim {
                parts.push(std::mem::take(&mut cur));
                pending_delim = true;
            }
        } else {
            pending_delim = false;
            cur.push(ch);
        }
    }
    parts.push(cur);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(n: u32) -> Vec<HintTarget> {
        (0..n).map(|id| HintTarget { id, text: String::new() }).collect()
    }

    fn text_targets(texts: &[&str]) -> Vec<HintTarget> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| HintTarget { id: i as u32, text: t.to_string() })
            .collect()
    }

    // ---- AlphabetHints ----

    #[test]
    fn alphabet_too_small_errors() {
        assert_eq!(AlphabetHints::new("a", &targets(3)).err(), Some(HintError::AlphabetTooSmall));
        assert!(AlphabetHints::new("ab", &targets(3)).is_ok());
    }

    #[test]
    fn labels_are_unique_and_prefix_free() {
        let n = 50;
        let h = AlphabetHints::new("abcd", &targets(n)).unwrap();
        let labels: Vec<&str> = h.labels().iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels.len() as u32, n);
        // Uniqueness.
        let mut sorted = labels.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), labels.len(), "labels must be unique");
        // Prefix-free: no label is a prefix of another.
        for a in &labels {
            for b in &labels {
                if a != b {
                    assert!(!b.starts_with(a), "{a} is a prefix of {b}");
                }
            }
        }
        // Only alphabet characters are used.
        for l in &labels {
            assert!(l.chars().all(|c| "abcd".contains(c)));
        }
    }

    #[test]
    fn labels_use_minimal_length() {
        // 4 targets over a 4-char alphabet fit in single characters.
        let h = AlphabetHints::new("abcd", &targets(4)).unwrap();
        assert!(h.labels().iter().all(|l| l.label.chars().count() == 1));
        // 5 targets force at least one 2-char label.
        let h2 = AlphabetHints::new("abcd", &targets(5)).unwrap();
        assert!(h2.labels().iter().any(|l| l.label.chars().count() == 2));
    }

    #[test]
    fn alphabet_prefix_match_narrows_then_activates() {
        let mut h = AlphabetHints::new("ab", &targets(4)).unwrap();
        // Labels for 4 targets over {a,b}: "aa","ba","ab","bb" (scattered).
        // Type the first char of some label; result should be Matching or
        // Activate depending on how many share that prefix.
        let labels: Vec<String> = h.labels().iter().map(|l| l.label.clone()).collect();
        let first = labels[0].chars().next().unwrap();
        let out = h.push_key(first);
        match out {
            MatchOutcome::Matching { labels: m, active } => {
                assert!(active.is_none());
                assert!(m.iter().all(|l| l.label.starts_with(first)));
            }
            MatchOutcome::Activate { .. } => {} // also valid if unique prefix
            MatchOutcome::NoMatch => panic!("prefix of an existing label should match"),
        }
    }

    #[test]
    fn alphabet_full_label_activates_that_target() {
        let mut h = AlphabetHints::new("ab", &targets(4)).unwrap();
        let target = h.labels()[2].clone();
        let mut out = MatchOutcome::NoMatch;
        for ch in target.label.chars() {
            out = h.push_key(ch);
        }
        assert_eq!(out, MatchOutcome::Activate { id: target.id, defer: false });
    }

    #[test]
    fn alphabet_unknown_key_is_no_match() {
        let mut h = AlphabetHints::new("ab", &targets(4)).unwrap();
        assert_eq!(h.push_key('z'), MatchOutcome::NoMatch);
    }

    #[test]
    fn alphabet_backspace_restores_then_signals_exit() {
        let mut h = AlphabetHints::new("ab", &targets(4)).unwrap();
        let first = h.labels()[0].label.chars().next().unwrap();
        h.push_key(first);
        assert!(h.pop_key().is_some()); // back to all matching
        assert!(h.pop_key().is_none()); // nothing left to pop -> exit
    }

    // ---- FilterHints ----

    #[test]
    fn filter_numeric_labels_are_base_n() {
        let h = FilterHints::new("0123456789", &targets(12)).unwrap();
        let labels = h.labels();
        assert_eq!(labels.len(), 12);
        // With 12 hints and base 10, labels run 1..=9 then 10,11,12.
        let set: std::collections::HashSet<&str> =
            labels.iter().map(|l| l.label.as_str()).collect();
        assert!(set.contains("1"));
        assert!(set.contains("10"));
        assert!(set.contains("12"));
    }

    #[test]
    fn filter_by_hint_number_prefix() {
        let mut h = FilterHints::new("0123456789", &targets(25)).unwrap();
        // Type "1": keep labels starting with "1" -> 1, 10..19 (if present).
        let out = h.push_key('1');
        if let MatchOutcome::Matching { labels, .. } = out {
            assert!(labels.iter().all(|l| l.label.starts_with('1')));
        } else {
            panic!("expected several matches, got {out:?}");
        }
    }

    #[test]
    fn filter_by_text_narrows_and_scores_whole_word_first() {
        let mut h = FilterHints::new(
            "0123456789",
            &text_targets(&["Compose message", "Reply", "Reply all", "Archive"]),
        )
        .unwrap();
        // Typing "reply" should keep the two Reply* entries and rank the exact
        // whole-word "Reply" (id 1) ahead of "Reply all" (id 2).
        let mut out = MatchOutcome::NoMatch;
        for ch in "reply".chars() {
            out = h.push_key(ch);
        }
        match out {
            MatchOutcome::Matching { labels, active } => {
                let ids: Vec<u32> = labels.iter().map(|l| l.id).collect();
                assert!(ids.contains(&1) && ids.contains(&2));
                assert!(!ids.contains(&0) && !ids.contains(&3));
                // The exact match "Reply" ranks first and is the active marker.
                assert_eq!(labels[0].id, 1);
                assert_eq!(active, Some(1));
            }
            other => panic!("expected two matches, got {other:?}"),
        }
    }

    #[test]
    fn filter_text_unique_match_defers_activation() {
        let mut h = FilterHints::new(
            "0123456789",
            &text_targets(&["Compose", "Reply", "Archive"]),
        )
        .unwrap();
        let mut out = MatchOutcome::NoMatch;
        for ch in "compose".chars() {
            out = h.push_key(ch);
        }
        // Single text match -> Activate, but deferred (user might keep typing).
        assert_eq!(out, MatchOutcome::Activate { id: 0, defer: true });
    }

    #[test]
    fn filter_text_no_match_is_rejected() {
        let mut h =
            FilterHints::new("0123456789", &text_targets(&["Reply", "Archive"])).unwrap();
        for ch in "xyz".chars() {
            // Each non-matching char: Vimium refuses text that matches nothing,
            // so the outcome should never claim a match.
            let out = h.push_key(ch);
            assert_eq!(out, MatchOutcome::NoMatch);
        }
    }

    #[test]
    fn filter_backspace_pops_then_exits() {
        let mut h = FilterHints::new("0123456789", &text_targets(&["Reply", "Archive"])).unwrap();
        h.push_key('r');
        assert!(h.pop_key().is_some());
        assert!(h.pop_key().is_none());
    }

    #[test]
    fn split_words_js_semantics() {
        let nums: Vec<char> = "0123456789".chars().collect();
        assert_eq!(split_words("", &nums), vec![""]);
        assert_eq!(split_words("ab", &nums), vec!["ab"]);
        assert_eq!(split_words("a--b", &nums), vec!["a", "b"]);
        assert_eq!(split_words("-a", &nums), vec!["", "a"]);
        assert_eq!(split_words("a-", &nums), vec!["a", ""]);
        // digits are separators because they're in number_chars
        assert_eq!(split_words("a1b", &nums), vec!["a", "b"]);
    }
}
