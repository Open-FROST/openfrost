//! This module holds the one check of hidden characters that every free-text field shares.
//!
//! BIP-21 labels and messages, BIP-329 labels, and the name, kind, manufacturer, and id fields of
//! a wallet card all use [`has_hidden_controls`]. A BIP-329 label first goes through
//! [`fold_line_breaks`], so a tab or a line break in a label becomes a space and doesn't fail.

use std::borrow::Cow;

/// Reports whether `text` holds a control character or a bidirectional formatting character.
///
/// A control character can break a line or hide the text that follows. A bidirectional control can
/// reorder the text on screen, so a label could show another address or amount than it holds.
pub(crate) fn has_hidden_controls(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || is_bidi_control(c))
}

/// Replaces each run of line breaks and tabs in `text` with one space.
///
/// A line break is a carriage return, a line feed, a next-line control, or a Unicode line or
/// paragraph separator. These are U+000D, U+000A, U+0085, U+2028, and U+2029. Some JSON Lines
/// readers split a line at each such character.
///
/// The result is never longer than `text`. Text without such characters comes back borrowed.
pub(crate) fn fold_line_breaks(text: &str) -> Cow<'_, str> {
    if !text.contains(is_line_break) {
        return Cow::Borrowed(text);
    }
    let mut folded = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        let line_break = is_line_break(c);
        if !line_break {
            folded.push(c);
        } else if !in_run {
            folded.push(' ');
        }
        in_run = line_break;
    }
    Cow::Owned(folded)
}

fn is_line_break(c: char) -> bool {
    matches!(c, '\t' | '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Reports whether `c` is a Unicode bidirectional embedding, override, isolate, or mark.
fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
    )
}

#[cfg(test)]
mod tests {
    use super::{fold_line_breaks, has_hidden_controls};

    #[test]
    fn every_control_and_bidi_class_is_hidden_and_plain_text_is_not() {
        let hidden = [
            '\0', '\t', '\n', '\u{1b}', '\u{7f}', '\u{85}', '\u{9f}', '\u{202a}', '\u{202e}',
            '\u{2066}', '\u{2069}', '\u{200e}', '\u{200f}', '\u{61c}',
        ];
        for c in hidden {
            assert!(has_hidden_controls(&format!("pay{c}ment")), "{c:?}");
        }
        for text in ["Rent July", "Café ☕", "日本語", "a\u{200d}b", ""] {
            assert!(!has_hidden_controls(text), "{text:?}");
        }
    }

    #[test]
    fn each_run_of_line_breaks_folds_to_one_space() {
        for (text, folded) in [
            ("a\tb\nc", "a b c"),
            ("x\r\n\t\ny", "x y"),
            ("\tlead and trail\n", " lead and trail "),
            ("two  spaces", "two  spaces"),
            ("", ""),
        ] {
            assert_eq!(fold_line_breaks(text), folded, "{text:?}");
        }
        assert!(matches!(
            fold_line_breaks("plain"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
}
