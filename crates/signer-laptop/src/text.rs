//! Text for the screen. Text from the app is made inert first: the app can put anything in a name
//! or a message, and nothing it sends may start a new line, hide characters or reorder them.

use std::ops::RangeInclusive;

/// What shows in place of a character that can't be shown as itself: a lozenge, which egui's
/// own fonts draw in every family. They have no glyph for U+FFFD, the usual replacement.
pub const REPLACEMENT: char = '\u{25CA}';
const SATS_PER_BTC: u64 = 100_000_000;
/// Characters per group when an address is shown, as wallets group them.
const ADDRESS_GROUP: usize = 4;
const THOUSANDS: usize = 3;

/// Characters that are invisible, or that move text around: Unicode's format characters
/// (category Cf, bidirectional overrides among them), line and paragraph separators, and the
/// marks and fillers that draw nothing.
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
];

/// `text` with every control character and hidden mark replaced by [`REPLACEMENT`], so it shows
/// on one line, in the order it was sent, with nothing hidden.
pub fn inert(text: &str) -> String {
    let shown = |c: char| match c.is_control() || HIDDEN.iter().any(|range| range.contains(&c)) {
        true => REPLACEMENT,
        false => c,
    };
    text.chars().map(shown).collect()
}

/// An address in groups of four characters, so it can be compared a group at a time.
pub fn grouped(address: &str) -> String {
    let chars: Vec<char> = address.chars().collect();
    let groups: Vec<String> = chars
        .chunks(ADDRESS_GROUP)
        .map(|group| group.iter().collect())
        .collect();
    groups.join(" ")
}

/// An amount in BTC, and in sats with thousands separators: "0.00060000 BTC (60,000 sat)".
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
