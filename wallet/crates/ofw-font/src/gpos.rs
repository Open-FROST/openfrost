//! This module reads GPOS pair adjustments (lookup type 2, formats 1 and 2), the kerning of most
//! current fonts. Extension lookups (type 9) that wrap pair adjustments count too. The parser
//! ignores lookup flags such as mark filtering.

use std::cmp::Ordering;

use crate::bytes::Bytes;
use crate::kern::{search, MAX_SUBTABLES};

const PAIR_ADJUSTMENT: u16 = 2;
const EXTENSION: u16 = 9;
/// An extension subtable has only one format.
const EXTENSION_FORMAT: u16 = 1;
const KERN_FEATURE: &[u8] = b"kern";
const FEATURE_RECORD: usize = 6;
/// A class-pair subtable's values start after its 16-byte header.
const PAIR_CLASSES: usize = 16;
const X_ADVANCE: u16 = 0x0004;
/// These value-record fields come before the x advance, two bytes each.
const BEFORE_X_ADVANCE: u16 = 0x0003;
/// These bound the lookup indices read and the lookups kept, so a hostile table can't make
/// parsing or layout slow.
const MAX_LOOKUP_INDICES: usize = 256;
const MAX_LOOKUPS: usize = 64;

/// `lookups` collects pair subtables in lookup-list order, within the lookup and subtable
/// limits. Only subtables of retained lookups count toward the subtable limit.
pub(crate) fn lookups(gpos: Bytes) -> Option<Vec<Vec<Bytes>>> {
    if gpos.u16(0)? != 1 {
        return None;
    }
    let features = gpos.tail(usize::from(gpos.u16(6)?))?;
    let list = gpos.tail(usize::from(gpos.u16(8)?))?;
    let mut indices = kern_lookup_indices(features)?;
    indices.sort_unstable();
    indices.dedup();
    let mut budget = MAX_SUBTABLES;
    let mut lookups = Vec::new();
    for index in indices {
        if let Some(subtables) = pair_subtables(list, index, budget).filter(|s| !s.is_empty()) {
            budget -= subtables.len();
            lookups.push(subtables);
            if budget == 0 || lookups.len() == MAX_LOOKUPS {
                break;
            }
        }
    }
    Some(lookups)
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

/// `pair_subtables` gives a lookup's pair subtables, unwrapping extensions. It gives nothing
/// for a lookup of another type, or for an index past the lookup list's count. It stops at
/// the remaining budget and keeps the subtables already read.
fn pair_subtables(list: Bytes, index: u16, budget: usize) -> Option<Vec<Bytes>> {
    if index >= list.u16(0)? {
        return None;
    }
    let lookup = list.tail(usize::from(list.u16(2 + 2 * usize::from(index))?))?;
    let kind = lookup.u16(0)?;
    let mut subtables = Vec::new();
    for at in (0..usize::from(lookup.u16(4)?))
        .take(budget)
        .map(|i| 6 + 2 * i)
    {
        let subtable = lookup.tail(usize::from(lookup.u16(at)?))?;
        let pairs = match kind {
            PAIR_ADJUSTMENT => subtable,
            EXTENSION
                if subtable.u16(0)? == EXTENSION_FORMAT && subtable.u16(2)? == PAIR_ADJUSTMENT =>
            {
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
pub(crate) fn pair_value(subtable: Bytes, left: u16, right: u16) -> Option<i32> {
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
            .i16(at.checked_add(value_size(format & BEFORE_X_ADVANCE))?)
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
    // The class counts come from the font, so the offset is checked on 32-bit targets too.
    let row = usize::from(left_class).checked_mul(usize::from(right_classes))?;
    let cell = row.checked_add(usize::from(right_class))?;
    x_advance(
        subtable,
        PAIR_CLASSES.checked_add(cell.checked_mul(record)?)?,
        first,
    )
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
