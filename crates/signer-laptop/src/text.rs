//! This module prepares text for the screen. Text from the app is made inert first, because the
//! app can put anything in a name or a message, and nothing it sends may start a new line, hide
//! characters or change their order.

use std::ops::RangeInclusive;

/// This is what shows in place of a character that can't be shown faithfully. It is a lozenge,
/// which egui's own fonts draw in every family. They have no glyph for U+FFFD, the usual
/// replacement.
pub const REPLACEMENT: char = '\u{25CA}';
const SATS_PER_BTC: u64 = 100_000_000;
/// This is how many characters go in a group when an address is shown, like in other wallets.
const ADDRESS_GROUP: usize = 4;
const THOUSANDS: usize = 3;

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
    // Enclosing marks: each draws a circle or a box over the character before the mark.
    '\u{0488}'..='\u{0489}',
    '\u{1ABE}'..='\u{1ABE}',
    '\u{20DD}'..='\u{20E0}',
    '\u{20E2}'..='\u{20E4}',
    '\u{A670}'..='\u{A672}',
];

/// These are the combining marks egui's fonts draw on top of the character before them, with no
/// width of their own. Marks of scripts the fonts can't draw show as boxes, which take their own room.
const COMBINING: &[RangeInclusive<char>] = &[
    '\u{0300}'..='\u{036F}',
    '\u{0483}'..='\u{0487}',
    '\u{1AB0}'..='\u{1AFF}',
    '\u{1DC0}'..='\u{1DFF}',
    '\u{20D0}'..='\u{20FF}',
    '\u{FE20}'..='\u{FE2F}',
];
/// This is how many marks one character keeps, enough for an accent. More stack into a smear that
/// can cover the lines around the character.
const MAX_MARKS: usize = 1;

/// `inert` replaces every control character, hidden mark, enclosing mark and combining mark past
/// the first on a character with [`REPLACEMENT`]. The text then shows on one line, in the order it
/// was sent, with nothing hidden or drawn on top of other text.
pub fn inert(text: &str) -> String {
    let mut marks = 0;
    let mut shown = |c: char| {
        marks = match within(COMBINING, c) {
            true => marks + 1,
            false => 0,
        };
        match c.is_control() || within(HIDDEN, c) || marks > MAX_MARKS {
            true => REPLACEMENT,
            false => c,
        }
    };
    text.chars().map(&mut shown).collect()
}

fn within(ranges: &[RangeInclusive<char>], c: char) -> bool {
    ranges.iter().any(|range| range.contains(&c))
}

/// `grouped` splits an address into groups of four characters, so it can be compared a group at a
/// time.
pub fn grouped(address: &str) -> String {
    let chars: Vec<char> = address.chars().collect();
    let groups: Vec<String> = chars
        .chunks(ADDRESS_GROUP)
        .map(|group| group.iter().collect())
        .collect();
    groups.join(" ")
}

/// `amount` writes an amount in BTC, and in sats with thousands separators, such as
/// "0.00060000 BTC (60,000 sat)".
pub fn amount(sats: u64) -> String {
    let (whole, fraction) = (sats / SATS_PER_BTC, sats % SATS_PER_BTC);
    format!("{whole}.{fraction:08} BTC ({} sat)", thousands(sats))
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(THOUSANDS) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `destination` shows an address in groups of four. A script with no address form shows as it
/// came.
pub fn destination(text: &str) -> String {
    let text = inert(text);
    match text.contains(' ') {
        true => text,
        false => grouped(&text),
    }
}
