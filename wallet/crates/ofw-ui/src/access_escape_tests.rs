//! These tests check that each hidden character gets its own token in an accessible name, and that
//! a cut name keeps whole tokens and ends with the truncation notice.

use super::{a11y_name, TRUNCATED};

const RLO: &str = "[U+202E RLO]";

#[test]
fn hidden_characters_get_distinct_tokens_and_shown_ones_stay() {
    let name = |label: &str| a11y_name("", label, 160);
    assert_eq!(name("Office\u{202E}Phone"), "Office[U+202E RLO]Phone");
    assert_eq!(name("Office\u{200B}Phone"), "Office[U+200B ZWSP]Phone");
    assert_eq!(name("a\nb\u{0}c\u{7}"), "a[LF]b[U+0000]c[U+0007]");
    assert_eq!(name("Cafe\u{301} \u{25CA}"), "Cafe\u{301} \u{25CA}");
}

#[test]
fn a_label_at_the_cap_fits_and_one_more_character_is_cut_with_the_notice() {
    let at_cap = "a".repeat(150);
    assert_eq!(
        a11y_name("Signer 1, ", &at_cap, 160),
        format!("Signer 1, {at_cap}")
    );
    let over = a11y_name("Signer 1, ", &"a".repeat(151), 160);
    assert!(over.ends_with(TRUNCATED) && over.chars().count() <= 160);
}

#[test]
fn a_cut_name_never_splits_a_token() {
    let label = "\u{202E}".repeat(100);
    for cap in 60..=200 {
        let name = a11y_name("Signer 1, ", &label, cap);
        assert!(name.chars().count() <= cap, "cap {cap}: {name}");
        let body = name.strip_prefix("Signer 1, ").unwrap();
        let body = body.strip_suffix(TRUNCATED).unwrap_or(body);
        assert_eq!(body, RLO.repeat(body.len() / RLO.len()), "cap {cap}");
    }
}

#[test]
fn literal_token_text_never_reads_as_a_generated_token() {
    let real = a11y_name("", "Office\u{202E}Phone", 160);
    let literal = a11y_name("", "Office[U+202E RLO]Phone", 160);
    assert_ne!(real, literal);
    assert_eq!(literal, "Office[U+005B]U+202E RLO]Phone");
}

#[test]
fn the_cap_holds_whatever_room_the_prefix_leaves() {
    let label = "\u{202E}".repeat(100);
    for prefix_len in [0, 30, 120, 200] {
        let prefix = "p".repeat(prefix_len);
        for cap in 0..=200 {
            let name = a11y_name(&prefix, &label, cap);
            assert!(
                name.chars().count() <= cap,
                "prefix {prefix_len}, cap {cap}"
            );
        }
    }
    let name = a11y_name(&"p".repeat(120), &"a".repeat(100), 160);
    assert!(name.ends_with(TRUNCATED) && name.chars().count() <= 160);
}

/// `FIXTURES` pairs each named character, and glyphs paint can't show, with the token it expects.
/// The design's sanitization fixtures ask for every bidi control and an unsupported glyph.
const FIXTURES: [(char, &str); 23] = [
    ('\n', "[LF]"),
    ('\r', "[CR]"),
    ('\u{061C}', "[U+061C ALM]"),
    ('\u{200B}', "[U+200B ZWSP]"),
    ('\u{200C}', "[U+200C ZWNJ]"),
    ('\u{200D}', "[U+200D ZWJ]"),
    ('\u{200E}', "[U+200E LRM]"),
    ('\u{200F}', "[U+200F RLM]"),
    ('\u{2028}', "[U+2028 LS]"),
    ('\u{2029}', "[U+2029 PS]"),
    ('\u{202A}', "[U+202A LRE]"),
    ('\u{202B}', "[U+202B RLE]"),
    ('\u{202C}', "[U+202C PDF]"),
    ('\u{202D}', "[U+202D LRO]"),
    ('\u{202E}', "[U+202E RLO]"),
    ('\u{2060}', "[U+2060 WJ]"),
    ('\u{2066}', "[U+2066 LRI]"),
    ('\u{2067}', "[U+2067 RLI]"),
    ('\u{2068}', "[U+2068 FSI]"),
    ('\u{2069}', "[U+2069 PDI]"),
    ('\u{FEFF}', "[U+FEFF BOM]"),
    ('\u{0149}', "[U+0149]"),
    ('\u{E000}', "[U+E000]"),
];

#[test]
fn every_bidi_control_and_unsupported_glyph_gets_its_own_token() {
    for (c, token) in FIXTURES {
        assert_eq!(a11y_name("", &format!("a{c}b"), 160), format!("a{token}b"));
    }
}

#[test]
fn a_label_that_spells_the_old_notice_never_reads_as_a_cut_name() {
    let old_notice = ", label truncated, full sanitized label available";
    let whole = a11y_name(
        "Signer 2, ",
        &format!("{}{old_notice}", "a".repeat(94)),
        160,
    );
    let cut = a11y_name(
        "Signer 2, ",
        &format!("{}{}", "a".repeat(94), "[".repeat(8)),
        160,
    );
    assert!(cut.ends_with(TRUNCATED) && !whole.ends_with(TRUNCATED));
    assert_ne!(whole, cut);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "trusted prefix holds a `[`")]
fn a_prefix_with_a_bracket_is_refused() {
    // The label would close the prefix's `[` into a token it never held.
    let _ = a11y_name("Note [", "U+202E RLO]", 160);
}

#[test]
fn cell_overflow_probe_never_publishes_an_elided_token() {
    for tail in ["[", "[b", "\n", "\u{200B}b"] {
        let raw = format!("{}{tail}", "a".repeat(10));
        let cell = super::a11y_cell(&raw, 100, 10);
        assert_eq!(cell, "aaaaaaaaa…");
        assert_eq!(super::a11y_cell(&raw, 10, 100), "aaaaaaa…");
    }
}

#[test]
fn large_labels_keep_an_exact_boundary_and_whole_tokens() {
    const LIMIT: usize = 65_536;
    let raw = "a".repeat(LIMIT);
    assert_eq!(a11y_name("", &raw, LIMIT), raw);
    let escaped = a11y_name("", &"[".repeat(LIMIT), LIMIT);
    let count = (LIMIT - TRUNCATED.len()) / "[U+005B]".len();
    assert_eq!(escaped, format!("{}{TRUNCATED}", "[U+005B]".repeat(count)));
}

#[test]
fn painted_label_drops_the_whole_accent_before_an_ellipsis() {
    assert_eq!(super::paint_label("ae\u{301}bc", 3), "a…");
    assert_eq!(super::paint_label("ae\u{301}", 3), "ae\u{301}");
    assert_eq!(super::paint_label("ae\u{301}bc", 0), "");
}

#[test]
fn name_and_cell_caps_preserve_the_accent_before_a_notice() {
    let label = format!("ae\u{301}{}", "x".repeat(160));
    assert_eq!(
        a11y_name("", &label, TRUNCATED.len() + 2),
        format!("a{TRUNCATED}")
    );
    assert_eq!(super::a11y_cell(&label, 5, 160), "a…");
    assert_eq!(super::a11y_cell(&label, 7, 160), "ae\u{301}…");
}

#[test]
fn live_speech_drops_the_whole_accent_before_a_notice() {
    let prefix = "a".repeat(crate::MAX_LIVE_ARG_CHARS - TRUNCATED.len() - 1);
    let text = format!("{prefix}e\u{301}{}", "x".repeat(80));
    assert_eq!(
        crate::sanitize_live_arg(&text),
        format!("{prefix}{TRUNCATED}")
    );
}

#[test]
fn signer_title_drops_the_whole_accent_at_the_shared_cap() {
    let prefix = "Signer 1, ";
    let nick = format!("{}e\u{301}xx", "x".repeat(160 - prefix.len() - 2));
    let title = crate::widgets::join_bounded_name(prefix, &nick, 160);
    assert!(title.ends_with("x…"), "{title}");
}

#[test]
fn blank_cells_ignore_spaces_but_keep_escaped_breaks() {
    for raw in ["   ", " \u{2002} ", &" ".repeat(513)] {
        assert!(super::a11y_cell(raw, 65_536, 512).is_empty());
    }
    assert_eq!(super::a11y_cell(" \n ", 65_536, 512), " [LF] ");
}

#[test]
fn signer_prefix_cuts_reserve_the_ellipsis_and_keep_accents_whole() {
    use crate::widgets::join_bounded_name as join;
    assert_eq!(join("abcd", "", 3), "ab…");
    assert_eq!(join("abc", "", 3), "abc");
    assert_eq!(join("abc", "d", 3), "ab…");
    assert_eq!(join("ae\u{301}b", "", 3), "a…");
    assert_eq!(join("ae", "\u{301}b", 3), "a…");
    assert_eq!(join("ab", "cd", 1), "…");
    assert_eq!(join("ab", "cd", 0), "");
}

#[test]
fn a_spoken_cut_keeps_marks_outside_the_display_filter_with_their_base() {
    for letter in ["\u{304b}\u{3099}", "\u{05d1}\u{05b0}", "e\u{301}\u{05b0}"] {
        let text = format!("x{letter}{}", "y".repeat(160));
        let full = 1 + letter.chars().count();
        for cut in 2..full {
            let name = a11y_name("", &text, TRUNCATED.len() + cut);
            assert_eq!(name, format!("x{TRUNCATED}"), "{letter:?} at {cut}");
            assert_eq!(super::a11y_cell(&text, 160, cut + 1), "x…");
        }
        let name = a11y_name("", &text, TRUNCATED.len() + full);
        assert_eq!(name, format!("x{letter}{TRUNCATED}"));
        assert_eq!(
            super::a11y_cell(&text, 160, full + 1),
            format!("x{letter}…")
        );
    }
}

#[test]
fn a_byte_cap_cannot_leave_an_unaccented_kana_in_a_table_cell() {
    let label = "x\u{304b}\u{3099}xxxxxxxx";
    let after_base = "x\u{304b}…".len();
    assert_eq!(super::a11y_cell(label, after_base, 160), "x…");
    assert_eq!(
        super::a11y_cell(label, "x\u{304b}\u{3099}…".len(), 160),
        "x\u{304b}\u{3099}…"
    );
}

#[test]
fn painted_caps_keep_the_entire_mark_sequence_with_the_base() {
    use crate::widgets::join_bounded_name as join;
    for group in ["か\u{3099}", "ב\u{05b0}", "e\u{301}\u{05b0}\u{3099}"] {
        let raw = format!("x{group}yz");
        let full = 1 + group.chars().count();
        for limit in 3..=full {
            assert_eq!(super::paint_label(&raw, limit), "x…");
            assert_eq!(join("x", &raw[1..], limit), "x…");
        }
        assert_eq!(super::paint_label(&raw, full + 1), format!("x{group}…"));
    }
}

#[test]
fn spacing_vowels_stay_attached_at_character_and_byte_limits() {
    let text = format!("xक\u{093e}{}", "x".repeat(160));
    assert_eq!(super::a11y_cell(&text, 100, 3), "x…");
    assert_eq!(super::a11y_cell(&text, "xक…".len(), 160), "x…");
    assert_eq!(super::paint_label(&text, 3), "x…");
    assert_eq!(
        a11y_name("", &text, TRUNCATED.len() + 2),
        format!("x{TRUNCATED}")
    );
    assert_eq!(
        super::a11y_cell(&text, "xक\u{093e}…".len(), 160),
        "xक\u{093e}…"
    );
}

#[test]
fn mark_classes_and_grapheme_extensions_continue_the_label() {
    // Nonspacing, enclosing and spacing marks, a spacing vowel letter and a skin tone.
    for mark in ['\u{05b0}', '\u{20dd}', '\u{102b}', '\u{0e33}', '\u{1f3ff}'] {
        assert!(super::continues_label(mark), "U+{:04X}", mark as u32);
    }
    for base in ['a', 'か', 'क', ' ', '…'] {
        assert!(!super::continues_label(base));
    }
}
