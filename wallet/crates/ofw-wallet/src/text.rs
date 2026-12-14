//! This module holds the one check of hidden characters that every free-text field shares.
//!
//! BIP-21 labels and messages, BIP-329 labels, and the name, kind, manufacturer, and id fields of
//! a wallet card all use [`has_hidden_controls`]. A text that one format refuses is therefore
//! refused by every format.

/// Reports whether `text` holds a control character or a bidirectional formatting character.
///
/// A control character can break a line or hide the text that follows. A bidirectional control can
/// reorder the text on screen, so a label could show another address or amount than it holds.
pub(crate) fn has_hidden_controls(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || is_bidi_control(c))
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
    use super::has_hidden_controls;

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
}
