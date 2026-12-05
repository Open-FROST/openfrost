//! This module reads kerning from GPOS pair adjustments (lookup type 2, formats 1 and 2) or from
//! the old kern table (format 0). A font whose GPOS holds pair kerning is read through GPOS
//! alone. Otherwise, and also when GPOS can't be read, the kern table counts.

use std::cmp::Ordering;

use crate::bytes::Bytes;
use crate::gpos;

/// A kern subtable in format 0 with the horizontal flag set, and the minimum and cross-stream
/// flags clear, holds pair kerning. Its override flag makes its pairs replace the sum so far.
const KERN_PAIRS: u16 = 0x0001;
const KERN_FORMAT_AND_FLAGS: u16 = 0xFF07;
const KERN_OVERRIDE: u16 = 0x0008;
const KERN_SUBTABLE_HEADER: usize = 6;
const KERN_PAIR: usize = 6;
/// This bounds the subtables each pair is looked up in, so a hostile table can't make layout
/// slow.
pub(crate) const MAX_SUBTABLES: usize = 256;

/// `Kerning` holds the subtables that hold kerning pairs.
#[derive(Clone, Debug, Default)]
pub(crate) enum Kerning<'a> {
    #[default]
    None,
    /// Each GPOS lookup holds pair subtables. The first subtable that holds a pair kerns that
    /// pair, and the values of the lookups are summed.
    Gpos(Vec<Vec<Bytes<'a>>>),
    /// The values of the kern table's subtables are summed, except where an override subtable
    /// replaces the sum.
    Kern(Vec<KernSubtable<'a>>),
}

/// `KernSubtable` holds the sorted pairs of one kern subtable in format 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KernSubtable<'a> {
    pairs: Bytes<'a>,
    replaces: bool,
}

impl<'a> Kerning<'a> {
    /// `parse` reads GPOS when it holds kerning, and the kern table otherwise. Kerning that
    /// can't be read leaves the font unkerned, because text still reads without kerning.
    pub(crate) fn parse(gpos: Option<Bytes<'a>>, kern: Option<Bytes<'a>>) -> Kerning<'a> {
        if let Some(lookups) = gpos.and_then(gpos::lookups).filter(|l| !l.is_empty()) {
            return Kerning::Gpos(lookups);
        }
        match kern.and_then(kern_subtables) {
            Some(subtables) if !subtables.is_empty() => Kerning::Kern(subtables),
            _ => Kerning::None,
        }
    }

    /// `between` gives the kerning between two glyphs, in font units.
    pub(crate) fn between(&self, left: u16, right: u16) -> i32 {
        match self {
            Kerning::None => 0,
            Kerning::Gpos(lookups) => lookups
                .iter()
                .filter_map(|lookup| {
                    lookup
                        .iter()
                        .find_map(|&s| gpos::pair_value(s, left, right))
                })
                .sum(),
            Kerning::Kern(subtables) => subtables.iter().fold(0, |sum, subtable| {
                match kern_pair(subtable.pairs, left, right) {
                    Some(value) if subtable.replaces => value,
                    Some(value) => sum + value,
                    None => sum,
                }
            }),
        }
    }
}

/// `search` finds an entry among `count` sorted entries, where `order` compares one entry with
/// the entry sought, and gives the entry's index.
pub(crate) fn search(count: usize, order: impl Fn(usize) -> Option<Ordering>) -> Option<usize> {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        match order(middle)? {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return Some(middle),
        }
    }
    None
}

/// `kern_subtables` keeps the kern table's plain pair subtables. Each subtable ends where its
/// length says, except the last, which runs to the end of the table, because a subtable of
/// more than 10,920 pairs overflows its 16-bit length. Apple's kern table, with its other
/// header, isn't read.
fn kern_subtables(kern: Bytes) -> Option<Vec<KernSubtable>> {
    if kern.u16(0)? != 0 {
        return None;
    }
    let total = usize::from(kern.u16(2)?);
    let mut subtables = Vec::new();
    let mut at = 4;
    for index in 0..total.min(MAX_SUBTABLES) {
        let length = usize::from(kern.u16(at + 2)?);
        let body = match index + 1 == total {
            true => kern.tail(at + KERN_SUBTABLE_HEADER)?,
            false => kern.slice(
                at + KERN_SUBTABLE_HEADER,
                length.checked_sub(KERN_SUBTABLE_HEADER)?,
            )?,
        };
        let coverage = kern.u16(at + 4)?;
        if coverage & KERN_FORMAT_AND_FLAGS == KERN_PAIRS {
            let replaces = coverage & KERN_OVERRIDE != 0;
            subtables.push(KernSubtable {
                pairs: body,
                replaces,
            });
        }
        at += length;
    }
    Some(subtables)
}

/// `kern_pair` looks up a pair in a format 0 subtable, whose pairs are sorted by both glyphs.
fn kern_pair(subtable: Bytes, left: u16, right: u16) -> Option<i32> {
    let key = (u32::from(left) << 16) | u32::from(right);
    let found = search(usize::from(subtable.u16(0)?), |i| {
        Some(subtable.u32(8 + KERN_PAIR * i)?.cmp(&key))
    })?;
    subtable.i16(8 + KERN_PAIR * found + 4).map(i32::from)
}
