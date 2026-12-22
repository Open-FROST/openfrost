//! This module makes untrusted text safe for the screen. A label from a user, a file or the
//! network can hold any character. Nothing in the label may start a new line, hide characters or
//! change their order. The rule follows the laptop signer's decision 23 in `doc/decisions.md`, and
//! adds U+0149, the private-use areas, Cyrillic marks and blocked marks.

use std::ops::RangeInclusive;

/// This is what shows in place of a character that can't be shown faithfully. It is the same
/// lozenge the laptop signer shows.
const LOZENGE: char = '\u{25CA}';
const ELLIPSIS: char = '…';

/// These characters are invisible, or reorder text. They are Unicode's format characters
/// (category Cf, bidirectional overrides among them), line and paragraph separators, and the
/// marks and fillers that draw no glyph.
const HIDDEN: &[RangeInclusive<char>] = &[
    '\u{00AD}'..='\u{00AD}',
    '\u{034F}'..='\u{034F}',
    '\u{0600}'..='\u{0605}',
    '\u{061C}'..='\u{061C}',
    '\u{06DD}'..='\u{06DD}',
    '\u{070F}'..='\u{070F}',
    '\u{0890}'..='\u{0891}',
    '\u{08E2}'..='\u{08E2}',
    '\u{115F}'..='\u{1160}',
    '\u{17B4}'..='\u{17B5}',
    '\u{180B}'..='\u{180F}',
    '\u{200B}'..='\u{200F}',
    '\u{2028}'..='\u{202E}',
    '\u{2060}'..='\u{206F}',
    '\u{3164}'..='\u{3164}',
    '\u{FE00}'..='\u{FE0F}',
    '\u{FEFF}'..='\u{FEFF}',
    '\u{FFA0}'..='\u{FFA0}',
    '\u{FFF9}'..='\u{FFFB}',
    '\u{110BD}'..='\u{110BD}',
    '\u{110CD}'..='\u{110CD}',
    '\u{13430}'..='\u{1343F}',
    '\u{1BCA0}'..='\u{1BCA3}',
    '\u{1D173}'..='\u{1D17A}',
    '\u{E0000}'..='\u{E0FFF}',
    // Enclosing marks draw a circle or a box over the character before the mark.
    '\u{0488}'..='\u{0489}',
    '\u{1ABE}'..='\u{1ABE}',
    '\u{20DD}'..='\u{20E0}',
    '\u{20E2}'..='\u{20E4}',
    '\u{A670}'..='\u{A672}',
];

/// These characters cannot be shown faithfully. Unicode deprecates U+0149, and Inter has no
/// glyph for U+0149. Private-use characters have no agreed meaning, and a bundled font can draw
/// them as marks with no advance.
const UNSHOWN: &[RangeInclusive<char>] = &[
    '\u{0149}'..='\u{0149}',
    '\u{E000}'..='\u{F8FF}',
    '\u{F0000}'..='\u{FFFFD}',
    '\u{100000}'..='\u{10FFFD}',
    // U+0313 and U+0315 draw through the middle of their base in Inter.
    '\u{0313}'..='\u{0313}',
    '\u{0315}'..='\u{0315}',
    // U+0323 has a positive advance in Inter, so it draws beside its base.
    '\u{0323}'..='\u{0323}',
    // These marks span two characters, strike through their base, or draw wider than half an em
    // in Inter.
    '\u{0334}'..='\u{0338}',
    // U+0343 is the canonical equivalent of U+0313 and draws into capitals and digits.
    '\u{0343}'..='\u{0343}',
    // U+0347 reaches more than 1/16 em below Inter's line box.
    '\u{0347}'..='\u{0347}',
    '\u{0356}'..='\u{0356}',
    '\u{035C}'..='\u{0362}',
    '\u{1DCB}'..='\u{1DCD}',
    '\u{1DFC}'..='\u{1DFC}',
    '\u{1DFF}'..='\u{1DFF}',
    '\u{20D0}'..='\u{20FF}',
    '\u{FE20}'..='\u{FE2F}',
];

/// These are combining marks, which draw over the preceding character.
const COMBINING: &[RangeInclusive<char>] = &[
    '\u{0300}'..='\u{036F}',
    '\u{0483}'..='\u{0487}',
    '\u{1AB0}'..='\u{1AFF}',
    '\u{1DC0}'..='\u{1DFF}',
    '\u{2DE0}'..='\u{2DFF}',
    '\u{A69E}'..='\u{A69F}',
];
/// This is how many marks one character keeps, enough for an accent. More stack into a smear
/// that can cover the text around the character.
const MAX_MARKS: usize = 1;

/// `display_safe` prepares untrusted text for the screen. It replaces every control character,
/// every hidden or reordering character, U+0149, and every private-use character with `◊`.
/// Controls cover C0, C1 and newlines, and reordering characters cover U+202A to U+202E, U+2066
/// to U+2069, U+200E, U+200F and U+061C. It also replaces U+0313, U+0315, U+0323, U+0343, U+0347,
/// overlays, wide single marks, double diacritics, symbol marks and half marks with `◊`. In Inter,
/// U+0323 advances the pen, U+0313, U+0315 and U+0343 cross letter bodies, and U+0347 leaves the
/// line box. A non-whitespace character takes at most one mark from the combining ranges, with
/// zero advance and width at most half an em in Inter. A blocked mark in those ranges also uses
/// its character's one mark. Extra marks on a character, a mark at the start, and a mark right
/// after whitespace become `◊`. The text then shows on one line in character order, with nothing
/// hidden. `display_safe` cuts text longer than `max_chars` characters to `max_chars` characters,
/// with `…` as the last character. `display_safe` reads at most `max_chars + 1` characters of the
/// text.
pub fn display_safe(text: &str, max_chars: usize) -> String {
    let mut shown = String::new();
    for (count, c) in display_safe_chars(text).enumerate() {
        if count == max_chars {
            if shown.pop().is_some() {
                shown.push(ELLIPSIS);
            }
            return shown;
        }
        shown.push(c);
    }
    shown
}

/// Apply the replacements of [`display_safe`] without truncation or a second text buffer.
pub fn display_safe_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    // A mark at the start or after whitespace has no character to sit on, so it counts as one
    // mark too many.
    let mut marks = MAX_MARKS;
    text.chars().map(move |c| {
        marks = match (within(COMBINING, c), c.is_whitespace()) {
            (true, _) => marks + 1,
            (false, true) => MAX_MARKS,
            (false, false) => 0,
        };
        let replaced = replaced_by_default(c) || marks > MAX_MARKS;
        if replaced {
            LOZENGE
        } else {
            c
        }
    })
}

fn within(ranges: &[RangeInclusive<char>], c: char) -> bool {
    ranges.iter().any(|range| range.contains(&c))
}

fn replaced_by_default(c: char) -> bool {
    c.is_control() || within(HIDDEN, c) || within(UNSHOWN, c)
}

/// A mandatory label needs a visible base character in its source.
/// Replacements and marks without a base cannot supply one.
pub fn is_label_content(c: char) -> bool {
    !c.is_whitespace() && !replaced_by_default(c) && !within(COMBINING, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_hidden_range_supplies_a_label() {
        for range in HIDDEN.iter().chain(UNSHOWN) {
            assert!(!range.clone().any(is_label_content));
        }
        assert!(is_label_content(LOZENGE));
        assert!(is_label_content('Z'));
    }
}
