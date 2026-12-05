//! This module reads kerning from GPOS pair adjustments (lookup type 2, formats 1 and 2) or from
//! the old kern table (format 0). A font with GPOS kerning is read through GPOS alone, as
//! shaping engines read such a font.

use std::cmp::Ordering;

use crate::bytes::Bytes;

const PAIR_ADJUSTMENT: u16 = 2;
const EXTENSION: u16 = 9;
const KERN_FEATURE: &[u8] = b"kern";
const FEATURE_RECORD: usize = 6;
const X_ADVANCE: u16 = 0x0004;
/// These value-record fields come before the x advance, two bytes each.
const BEFORE_X_ADVANCE: u16 = 0x0003;
/// A kern subtable in format 0 with only the horizontal flag set holds plain pair kerning.
const KERN_PLAIN_PAIRS: u16 = 0x0001;
const KERN_FORMAT_AND_FLAGS: u16 = 0xFF0F;
const KERN_SUBTABLE_HEADER: usize = 6;
const KERN_PAIR: usize = 6;
/// These bound the lookup indices read, the lookups kept and the subtables each pair is looked
/// up in, so a hostile table can't make parsing or layout slow.
const MAX_LOOKUP_INDICES: usize = 256;
const MAX_LOOKUPS: usize = 64;
const MAX_SUBTABLES: usize = 256;

/// `Kerning` holds the subtables that hold kerning pairs.
#[derive(Clone, Debug, Default)]
pub(crate) enum Kerning<'a> {
    #[default]
    None,
    /// Each GPOS lookup holds pair subtables. The first subtable that holds a pair kerns that
    /// pair, and the values of the lookups are summed.
    Gpos(Vec<Vec<Bytes<'a>>>),
    /// The values of the kern table's subtables are summed.
    Kern(Vec<Bytes<'a>>),
}

impl<'a> Kerning<'a> {
    /// `parse` reads GPOS when it holds kerning, and the kern table otherwise. Kerning that
    /// can't be read leaves the font unkerned, because text still reads without kerning.
    pub(crate) fn parse(gpos: Option<Bytes<'a>>, kern: Option<Bytes<'a>>) -> Kerning<'a> {
        if let Some(lookups) = gpos.and_then(gpos_lookups).filter(|l| !l.is_empty()) {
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
                .filter_map(|lookup| lookup.iter().find_map(|&s| pair_value(s, left, right)))
                .sum(),
            Kerning::Kern(subtables) => subtables
                .iter()
                .filter_map(|&subtable| kern_pair(subtable, left, right))
                .sum(),
        }
    }
}

/// `gpos_lookups` collects the pair subtables of every lookup a kern feature names, in the
/// order of the lookup list.
fn gpos_lookups(gpos: Bytes) -> Option<Vec<Vec<Bytes>>> {
    if gpos.u16(0)? != 1 {
        return None;
    }
    let features = gpos.tail(usize::from(gpos.u16(6)?))?;
    let list = gpos.tail(usize::from(gpos.u16(8)?))?;
    let mut indices = kern_lookup_indices(features)?;
    indices.sort_unstable();
    indices.dedup();
    let mut budget = MAX_SUBTABLES;
    let lookups = indices.into_iter().take(MAX_LOOKUPS);
    let lookups = lookups.filter_map(|index| pair_subtables(list, index, &mut budget));
    Some(lookups.filter(|subtables| !subtables.is_empty()).collect())
}

fn kern_lookup_indices(features: Bytes) -> Option<Vec<u16>> {
    let mut indices = Vec::new();
    for record in 0..usize::from(features.u16(0)?) {
        let at = 2 + FEATURE_RECORD * record;
        if features.slice(at, 4)?.raw() != KERN_FEATURE {
            continue;
        }
        let feature = features.tail(usize::from(features.u16(at + 4)?))?;
        for index in 0..usize::from(feature.u16(2)?) {
            indices.push(feature.u16(4 + 2 * index)?);
            if indices.len() == MAX_LOOKUP_INDICES {
                return Some(indices);
            }
        }
    }
    Some(indices)
}

/// `pair_subtables` gives a lookup's pair subtables, unwrapping extensions, or nothing for a
/// lookup of another type.
fn pair_subtables<'a>(list: Bytes<'a>, index: u16, budget: &mut usize) -> Option<Vec<Bytes<'a>>> {
    let lookup = list.tail(usize::from(list.u16(2 + 2 * usize::from(index))?))?;
    let kind = lookup.u16(0)?;
    let mut subtables = Vec::new();
    for at in (0..usize::from(lookup.u16(4)?)).map(|i| 6 + 2 * i) {
        *budget = budget.checked_sub(1)?;
        let subtable = lookup.tail(usize::from(lookup.u16(at)?))?;
        let pairs = match kind {
            PAIR_ADJUSTMENT => subtable,
            EXTENSION if subtable.u16(2)? == PAIR_ADJUSTMENT => {
                subtable.tail(subtable.u32(4)? as usize)?
            }
            _ => return None,
        };
        subtables.push(pairs);
    }
    Some(subtables)
}

/// `pair_value` gives the x advance a pair subtable adds after `left` when `right` follows,
/// or nothing when the subtable doesn't cover the pair. The second glyph's value record moves
/// only that glyph, and this layout ignores the record.
fn pair_value(subtable: Bytes, left: u16, right: u16) -> Option<i32> {
    let coverage = subtable.tail(usize::from(subtable.u16(2)?))?;
    let covered = coverage_index(coverage, left)?;
    let (first, second) = (subtable.u16(4)?, subtable.u16(6)?);
    let record = value_size(first) + value_size(second);
    match subtable.u16(0)? {
        1 => pair_from_list(subtable, covered, first, record, right),
        2 => pair_from_classes(subtable, first, record, left, right),
        _ => None,
    }
}

fn value_size(format: u16) -> usize {
    2 * (format & 0xFF).count_ones() as usize
}

fn x_advance(table: Bytes, at: usize, format: u16) -> Option<i32> {
    match format & X_ADVANCE {
        0 => Some(0),
        _ => table
            .i16(at + value_size(format & BEFORE_X_ADVANCE))
            .map(i32::from),
    }
}

/// `pair_from_list` reads format 1, where each covered glyph has a sorted list of its kerning
/// partners.
fn pair_from_list(
    subtable: Bytes,
    covered: usize,
    first: u16,
    record: usize,
    right: u16,
) -> Option<i32> {
    if covered >= usize::from(subtable.u16(8)?) {
        return None;
    }
    let set = subtable.tail(usize::from(subtable.u16(10 + 2 * covered)?))?;
    let entry = 2 + record;
    let found = search(usize::from(set.u16(0)?), |i| {
        Some(set.u16(2 + i * entry)?.cmp(&right))
    })?;
    x_advance(set, 2 + found * entry + 2, first)
}

/// `pair_from_classes` reads format 2, where each pair of glyph classes has one value.
fn pair_from_classes(
    subtable: Bytes,
    first: u16,
    record: usize,
    left: u16,
    right: u16,
) -> Option<i32> {
    let left_class = class(subtable.tail(usize::from(subtable.u16(8)?))?, left);
    let right_class = class(subtable.tail(usize::from(subtable.u16(10)?))?, right);
    let (left_classes, right_classes) = (subtable.u16(12)?, subtable.u16(14)?);
    if left_class >= left_classes || right_class >= right_classes {
        return None;
    }
    let cell = usize::from(left_class) * usize::from(right_classes) + usize::from(right_class);
    x_advance(subtable, 16 + cell * record, first)
}

/// `coverage_index` gives a glyph's index in a coverage table, from a sorted list (format 1)
/// or sorted ranges (format 2).
fn coverage_index(coverage: Bytes, glyph: u16) -> Option<usize> {
    let count = usize::from(coverage.u16(2)?);
    match coverage.u16(0)? {
        1 => search(count, |i| Some(coverage.u16(4 + 2 * i)?.cmp(&glyph))),
        2 => {
            let (start, first_index) = range(coverage, count, glyph)?;
            Some(usize::from(first_index) + usize::from(glyph - start))
        }
        _ => None,
    }
}

/// `class` gives a glyph's class from a class table, from a run of glyphs (format 1) or sorted
/// ranges (format 2). A glyph the table leaves out is in class 0.
fn class(classes: Bytes, glyph: u16) -> u16 {
    let found = match classes.u16(0) {
        Some(1) => classes.u16(2).and_then(|start| {
            let index = usize::from(glyph.checked_sub(start)?);
            match index < usize::from(classes.u16(4)?) {
                true => classes.u16(6 + 2 * index),
                false => None,
            }
        }),
        Some(2) => classes
            .u16(2)
            .and_then(|count| range(classes, usize::from(count), glyph))
            .map(|(_, class)| class),
        _ => None,
    };
    found.unwrap_or(0)
}

/// `range` finds the range that holds `glyph` among sorted records of a start glyph, an end
/// glyph and a value, which begin at byte 4. It gives the range's start and value.
fn range(table: Bytes, count: usize, glyph: u16) -> Option<(u16, u16)> {
    let record = |i: usize| 4 + 6 * i;
    let found = search(count, |i| {
        let (start, end) = (table.u16(record(i))?, table.u16(record(i) + 2)?);
        Some(match (glyph < start, glyph > end) {
            (true, _) => Ordering::Greater,
            (_, true) => Ordering::Less,
            _ => Ordering::Equal,
        })
    })?;
    Some((table.u16(record(found))?, table.u16(record(found) + 4)?))
}

/// `search` finds an entry among `count` sorted entries, where `order` compares one entry with
/// the entry sought, and gives the entry's index.
fn search(count: usize, order: impl Fn(usize) -> Option<Ordering>) -> Option<usize> {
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

/// `kern_subtables` keeps the kern table's plain pair subtables. Apple's kern table, with its
/// other header, isn't read.
fn kern_subtables(kern: Bytes) -> Option<Vec<Bytes>> {
    if kern.u16(0)? != 0 {
        return None;
    }
    let mut subtables = Vec::new();
    let mut at = 4;
    for _ in 0..usize::from(kern.u16(2)?).min(MAX_SUBTABLES) {
        let length = usize::from(kern.u16(at + 2)?);
        if kern.u16(at + 4)? & KERN_FORMAT_AND_FLAGS == KERN_PLAIN_PAIRS {
            subtables.push(kern.tail(at + KERN_SUBTABLE_HEADER)?);
        }
        if length < KERN_SUBTABLE_HEADER {
            break;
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
