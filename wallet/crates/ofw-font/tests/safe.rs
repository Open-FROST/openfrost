//! These tests check that text from users, files and the network shows on one line, in the order
//! it came, with nothing hidden.

use ofw_font::display_safe;

const LOZENGE: char = '◊';

#[test]
fn controls_and_bidi_overrides_become_lozenges() {
    assert_eq!(display_safe("a\u{202E}b\nc", 100), "a◊b◊c");
}

#[test]
fn every_listed_character_becomes_a_lozenge() {
    let listed = (0x00..=0x1F)
        .chain(0x7F..=0x9F)
        .chain(0x202A..=0x202E)
        .chain(0x2066..=0x2069)
        .chain(0x200E..=0x200F)
        .chain([0x061C]);
    for code in listed {
        let c = char::from_u32(code).unwrap();
        let text = format!("a{c}b");
        assert_eq!(display_safe(&text, 10), "a◊b", "U+{code:04X} shows");
    }
}

#[test]
fn hidden_characters_become_lozenges() {
    for c in [
        '\u{00AD}', '\u{200B}', '\u{2028}', '\u{2029}', '\u{2060}', '\u{FEFF}',
    ] {
        let shown = display_safe(&format!("a{c}b"), 10);
        assert_eq!(shown, "a◊b", "U+{:04X} shows", c as u32);
    }
}

#[test]
fn private_use_characters_from_every_area_become_lozenges() {
    let samples = [
        '\u{E000}',
        '\u{F6D7}',
        '\u{F8FF}',
        '\u{F0000}',
        '\u{FFFFD}',
        '\u{100000}',
        '\u{10FFFD}',
    ];
    for c in samples {
        let shown = display_safe(&format!("a{c}b"), 10);
        assert_eq!(shown, "a◊b", "U+{:04X} shows", u32::from(c));
    }
}

#[test]
fn deprecated_apostrophe_n_becomes_a_lozenge() {
    assert_eq!(display_safe("a\u{0149}b", 10), "a◊b");
}

#[test]
fn overlay_wide_spanning_symbol_and_half_marks_become_lozenges() {
    let blocked = ['\u{0313}', '\u{0315}', '\u{0323}']
        .into_iter()
        .chain('\u{0334}'..='\u{0338}')
        .chain(['\u{0343}', '\u{0347}', '\u{0356}'])
        .chain('\u{035C}'..='\u{0362}')
        .chain('\u{1DCB}'..='\u{1DCD}')
        .chain(['\u{1DFC}', '\u{1DFF}'])
        .chain('\u{20D0}'..='\u{20FF}')
        .chain('\u{FE20}'..='\u{FE2F}');
    for mark in blocked {
        let shown = display_safe(&format!("o{mark}x"), 10);
        assert_eq!(shown, "o◊x", "U+{:04X} shows", u32::from(mark));
    }
}

#[test]
fn cyrillic_combining_marks_keep_one_mark_per_character() {
    for mark in ['\u{2DE0}', '\u{2DFF}', '\u{A69E}', '\u{A69F}'] {
        let code = u32::from(mark);
        assert_eq!(
            display_safe(&format!("a{mark}{mark}x"), 10),
            format!("a{mark}◊x"),
            "U+{code:04X} stacks"
        );
        assert_eq!(
            display_safe(&format!("a{mark}b{mark}"), 10),
            format!("a{mark}b{mark}"),
            "U+{code:04X} drops"
        );
        assert_eq!(
            display_safe(&format!("{mark}a"), 10),
            "◊a",
            "U+{code:04X} leads"
        );
    }
}

#[test]
fn a_pile_of_combining_marks_keeps_one_mark() {
    assert_eq!(display_safe("e\u{301}\u{301}\u{301}x", 10), "e\u{301}◊◊x");
    assert_eq!(display_safe("e\u{301}a\u{301}", 10), "e\u{301}a\u{301}");
}

#[test]
fn a_blocked_mark_uses_its_characters_one_mark() {
    assert_eq!(display_safe("a\u{0338}\u{0301}", 10), "a◊◊");
}

#[test]
fn a_mark_with_no_character_before_it_becomes_a_lozenge() {
    assert_eq!(display_safe("\u{301}a", 10), "◊a");
    assert_eq!(display_safe("\u{301}\u{301}", 10), "◊◊");
}

#[test]
fn a_mark_after_whitespace_becomes_a_lozenge() {
    for space in ['\u{0020}', '\u{00A0}', '\u{200A}'] {
        let code = u32::from(space);
        assert_eq!(
            display_safe(&format!("i{space}\u{301}i\u{301}"), 10),
            format!("i{space}◊i\u{301}"),
            "U+{code:04X} lets a mark sit on whitespace"
        );
    }
}

#[test]
fn plain_text_passes_unchanged() {
    let text = "Rent, December: ₿0.001 to Zoë, Łódź and Ærø";
    assert_eq!(display_safe(text, 255), text);
}

#[test]
fn long_text_is_cut_with_an_ellipsis() {
    let shown = display_safe(&"x".repeat(300), 255);
    assert!(shown.ends_with('…'), "{shown}");
    assert_eq!(shown.chars().count(), 255);
}

#[test]
fn text_at_the_limit_stays_whole() {
    let text = "x".repeat(255);
    assert_eq!(display_safe(&text, 255), text);
    assert_eq!(display_safe("ab", 1), "…");
    assert_eq!(display_safe("ab", 0), "");
}

#[test]
fn a_huge_hostile_label_stays_bounded() {
    let label = "\u{202E}\n\u{200B}".repeat(100_000);
    let shown = display_safe(&label, 255);
    assert_eq!(shown.chars().count(), 255);
    assert!(shown.chars().take(254).all(|c| c == LOZENGE), "{shown}");
}
