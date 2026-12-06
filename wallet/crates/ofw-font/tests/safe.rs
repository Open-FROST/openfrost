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

/// These are the first and last characters of each range of hidden and enclosing characters, so
/// a range that leaves the table, or shrinks at either end, fails the test.
const HIDDEN_ENDS: [(u32, u32); 30] = [
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
    (0x0488, 0x0489),
    (0x1ABE, 0x1ABE),
    (0x20DD, 0x20E0),
    (0x20E2, 0x20E4),
    (0xA670, 0xA672),
];

#[test]
fn both_ends_of_every_hidden_range_become_lozenges() {
    for code in HIDDEN_ENDS.iter().flat_map(|&(first, last)| [first, last]) {
        let c = char::from_u32(code).unwrap();
        let shown = display_safe(&format!("a{c}b"), 10);
        assert_eq!(shown, "a◊b", "U+{code:04X} shows");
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
