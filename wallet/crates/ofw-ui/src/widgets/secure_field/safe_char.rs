//! This module maps one secret Unicode scalar to a display-safe character without heap
//! allocation.

use std::ops::RangeInclusive;

const LOZENGE: char = '\u{25CA}';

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
    '\u{0488}'..='\u{0489}',
    '\u{1ABE}'..='\u{1ABE}',
    '\u{20DD}'..='\u{20E0}',
    '\u{20E2}'..='\u{20E4}',
    '\u{A670}'..='\u{A672}',
];

const UNSHOWN_OR_COMBINING: &[RangeInclusive<char>] = &[
    '\u{0149}'..='\u{0149}',
    '\u{0300}'..='\u{036F}',
    '\u{0483}'..='\u{0487}',
    '\u{1AB0}'..='\u{1AFF}',
    '\u{1DC0}'..='\u{1DFF}',
    '\u{20D0}'..='\u{20FF}',
    '\u{2DE0}'..='\u{2DFF}',
    '\u{A69E}'..='\u{A69F}',
    '\u{E000}'..='\u{F8FF}',
    '\u{FE20}'..='\u{FE2F}',
    '\u{F0000}'..='\u{FFFFD}',
    '\u{100000}'..='\u{10FFFD}',
];

/// `safe_secret_char` replaces control, hidden, bidi, combining and private-use scalars with `◊`
/// in place without allocating.
pub(super) fn safe_secret_char(c: char) -> char {
    if c.is_control() || in_ranges(HIDDEN, c) || in_ranges(UNSHOWN_OR_COMBINING, c) {
        LOZENGE
    } else {
        c
    }
}

fn in_ranges(ranges: &[RangeInclusive<char>], c: char) -> bool {
    ranges.iter().any(|r| r.contains(&c))
}
