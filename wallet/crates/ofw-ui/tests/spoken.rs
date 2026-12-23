//! Verify speech against the same sanitizer that wallet announcements use.
use ofw_ui::{sanitize_live_arg, spoken_text};

#[test]
fn named_escapes_have_stable_speech() {
    for (c, words) in [
        ('\u{000A}', "line feed"),
        ('\u{000D}', "carriage return"),
        ('\u{061C}', "Arabic letter mark"),
        ('\u{200B}', "zero width space"),
        ('\u{200C}', "zero width non-joiner"),
        ('\u{200D}', "zero width joiner"),
        ('\u{200E}', "left-to-right mark"),
        ('\u{200F}', "right-to-left mark"),
        ('\u{2028}', "line separator"),
        ('\u{2029}', "paragraph separator"),
        ('\u{202A}', "left-to-right embedding"),
        ('\u{202B}', "right-to-left embedding"),
        ('\u{202C}', "pop directional formatting"),
        ('\u{202D}', "left-to-right override"),
        ('\u{202E}', "right-to-left override"),
        ('\u{2060}', "word joiner"),
        ('\u{2066}', "left-to-right isolate"),
        ('\u{2067}', "right-to-left isolate"),
        ('\u{2068}', "first strong isolate"),
        ('\u{2069}', "pop directional isolate"),
        ('\u{FEFF}', "byte order mark"),
    ] {
        assert_eq!(spoken_text(&sanitize_live_arg(&c.to_string())), words);
    }
}

#[test]
fn controls_and_unicode_are_words() {
    for (c, words) in [
        ('\0', "null"),
        ('\u{07}', "bell"),
        ('\t', "horizontal tab"),
        ('\u{7F}', "delete"),
        ('\u{85}', "next line"),
        ('\u{9F}', "application program command"),
        ('\u{E000}', "Unicode U plus Echo zero zero zero"),
        ('\u{110BD}', "Unicode U plus one one zero Bravo Delta"),
        (
            '\u{10FFFD}',
            "Unicode U plus one zero Foxtrot Foxtrot Foxtrot Delta",
        ),
    ] {
        assert_eq!(spoken_text(&sanitize_live_arg(&c.to_string())), words);
    }
}

#[test]
fn all_controls_have_distinct_names() {
    let mut names = std::collections::BTreeSet::new();
    for c in ('\0'..='\u{1F}').chain('\u{7F}'..='\u{9F}') {
        let token = sanitize_live_arg(&c.to_string());
        let words = spoken_text(&token);
        assert!(!words.is_empty() && !words.starts_with("Unicode"));
        assert!(!words.contains(['[', ']']) && !words.contains(char::is_control));
        assert!(
            names.insert(words.into_owned()),
            "duplicate name for {token}"
        );
    }
}

#[test]
fn only_generated_tokens_are_spoken_once() {
    let sanitized = sanitize_live_arg("[LF]\n\r[U+202E RLO]");
    assert_eq!(
        spoken_text(&sanitized),
        "left square bracket LF] line feed carriage return left square bracket U+202E RLO]"
    );
    let truncated = sanitize_live_arg(&"\n".repeat(100));
    assert!(spoken_text(&truncated)
        .ends_with("line feed label truncated, full sanitized label available"));
    for plain in [
        "a  b",
        "[unknown]",
        "[U+0]",
        "[U+D800]",
        "[U+1000000]",
        "[LF",
    ] {
        assert_eq!(spoken_text(&plain.into()), plain);
    }
}

#[test]
fn only_the_sanitizer_can_mark_a_token() {
    use ofw_ui::{A11yNode, Announcement, NodeId, Rect, Role};
    const LOOKALIKE: &str = "[U+202E RLO]";
    for role in Role::ALL {
        let node = A11yNode::new(NodeId::next(), role, LOOKALIKE, Rect::ZERO);
        assert_eq!(spoken_text(&node.name), LOOKALIKE, "{role:?}");
    }
    let raw = Announcement::assertive("A\u{202e}B [LF] \u{200b}");
    assert_eq!(
        spoken_text(&raw.text),
        "A right-to-left override B [LF] zero width space"
    );
    let generated = Announcement::polite(sanitize_live_arg("\u{202e}"));
    assert_eq!(spoken_text(&generated.text), "right-to-left override");
}
