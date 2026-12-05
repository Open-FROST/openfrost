//! This module builds the cmap, kern and GPOS tables of the tiny test fonts.

use super::{neg, words};

/// `cmap` writes a cmap table with one encoding record per subtable.
pub fn cmap(records: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut offset = 4 + 8 * records.len();
    let mut cmap = words(&[0, records.len() as u16]);
    for (platform, encoding, subtable) in records {
        cmap.extend(words(&[*platform, *encoding]));
        cmap.extend((offset as u32).to_be_bytes());
        offset += subtable.len();
    }
    for (_, _, subtable) in records {
        cmap.extend(subtable);
    }
    cmap
}

/// `format_12` maps a space, A, B, the ellipsis and an emoji.
pub fn format_12() -> Vec<u8> {
    let groups = [
        (0x20, 0x20, 4),
        (0x41, 0x42, 1),
        (0x2026, 0x2026, 5),
        (0x1F600, 0x1F600, 3),
    ];
    let mut subtable = words(&[12, 0]);
    subtable.extend(((16 + 12 * groups.len()) as u32).to_be_bytes());
    subtable.extend(0u32.to_be_bytes());
    subtable.extend((groups.len() as u32).to_be_bytes());
    for (start, end, glyph) in groups {
        for value in [start, end, glyph] {
            subtable.extend(u32::to_be_bytes(value));
        }
    }
    subtable
}

/// `format_4` maps A and B to `glyphs` through the glyph array, at the place an
/// idRangeOffset gives.
pub fn format_4(glyphs: [u16; 2]) -> Vec<u8> {
    [
        words(&[4, 36, 0, 4, 4, 1, 0]),
        words(&[0x42, 0xFFFF, 0, 0x41, 0xFFFF]),
        words(&[0, 1, 4, 0]),
        words(&glyphs),
    ]
    .concat()
}

/// `unicode_12` is a cmap with only the format 12 subtable.
pub fn unicode_12() -> Vec<u8> {
    cmap(&[(3, 10, format_12())])
}

/// `kern_table` kerns B closer to A, pushes the ellipsis away from A, and pulls the ellipsis
/// closer to a space. A second, cross-stream subtable must count for nothing.
pub fn kern_table() -> Vec<u8> {
    [
        words(&[0, 2]),
        words(&[0, 32, 0x0001, 3, 12, 1, 6]),
        words(&[1, 2, neg(-50), 1, 5, 500, 4, 5, neg(-300)]),
        words(&[0, 20, 0x0005, 1, 6, 0, 0]),
        words(&[1, 2, neg(-1000)]),
    ]
    .concat()
}

/// `override_kern_table` adds -50 for A and B, then a subtable with the override flag sets
/// A and B to -80, and B and A to -10.
pub fn override_kern_table() -> Vec<u8> {
    [
        words(&[0, 2]),
        words(&[0, 20, 0x0001, 1, 6, 0, 0]),
        words(&[1, 2, neg(-50)]),
        words(&[0, 26, 0x0009, 2, 12, 1, 0]),
        words(&[1, 2, neg(-80), 2, 1, neg(-10)]),
    ]
    .concat()
}

/// `long_kern_table` has 257 subtables, one more than the parser reads. The 256th claims two
/// pairs but holds a single pair, and the 257th subtable's header follows it, which reads as
/// glyphs 0 and 14 with a value of 1.
pub fn long_kern_table() -> Vec<u8> {
    let mut kern = words(&[0, 257]);
    for _ in 0..255 {
        kern.extend(words(&[0, 14, 0x0001, 0, 0, 0, 0]));
    }
    kern.extend(words(&[0, 20, 0x0001, 2, 6, 0, 0, 3, 3, neg(-9)]));
    kern.extend(words(&[0, 14, 0x0001, 0, 0, 0, 0]));
    kern
}

/// `lying_kern_table` has a first subtable that claims two pairs but holds a single pair. The
/// second "pair" it claims is the next subtable's header, which reads as glyphs 0 and 20 with a
/// value of 1.
pub fn lying_kern_table() -> Vec<u8> {
    [
        words(&[0, 2]),
        words(&[0, 20, 0x0001, 2, 6, 0, 0]),
        words(&[1, 2, neg(-50)]),
        words(&[0, 20, 0x0001, 1, 6, 0, 0]),
        words(&[3, 3, neg(-9)]),
    ]
    .concat()
}

/// `gpos_table` holds two kerning lookups. The first is two extensions that each wrap a pair
/// list (format 1) for A and B, and only the first may count. The second kerns by class
/// (format 2), with an x placement before each x advance.
pub fn gpos_table() -> Vec<u8> {
    let first = lookup(
        9,
        vec![extension(pair_list(-30)), extension(pair_list(-99))],
    );
    let second = lookup(2, vec![class_pairs()]);
    gpos(2, vec![first, second])
}

/// `gpos_with_hidden_lookup` holds one lookup, and a second lookup that only a reader
/// ignoring the lookup count would find. The kern feature names both.
pub fn gpos_with_hidden_lookup() -> Vec<u8> {
    let shown = lookup(2, vec![pair_list(-30)]);
    let hidden = lookup(2, vec![pair_list(-99)]);
    gpos(1, vec![shown, hidden])
}

/// `gpos_with_unknown_extension` kerns A and B only through an extension in an unknown format.
pub fn gpos_with_unknown_extension() -> Vec<u8> {
    let unknown = lookup(9, vec![extension_in_format(2, pair_list(-30))]);
    gpos(1, vec![unknown])
}

/// `gpos` writes a GPOS table whose kern feature names lookups 0 and 1. The lookup list
/// counts `count` lookups, and holds an offset for each of `lookups`.
fn gpos(count: u16, lookups: Vec<Vec<u8>>) -> Vec<u8> {
    let mut features = words(&[1]);
    features.extend(b"kern");
    features.extend(words(&[8, 0, 2, 0, 1]));
    let mut offset = 2 + 2 * lookups.len();
    let mut list = words(&[count]);
    for lookup in &lookups {
        list.extend(words(&[offset as u16]));
        offset += lookup.len();
    }
    list.extend(lookups.concat());
    let mut gpos = words(&[1, 0, 0, 10, 10 + features.len() as u16]);
    gpos.extend(features);
    gpos.extend(list);
    gpos
}

/// `pair_list` kerns glyph 1 against glyph 2 by `value`.
fn pair_list(value: i16) -> Vec<u8> {
    [
        words(&[1, 12, 4, 0, 1, 18]),
        words(&[1, 1, 1]),
        words(&[1, 2, neg(value)]),
    ]
    .concat()
}

/// `class_pairs` covers glyphs 1 and 2. Glyph 2 is in left class 1 and glyph 1 in right class
/// 1, and each value holds an x placement of 55 before its x advance.
fn class_pairs() -> Vec<u8> {
    [
        words(&[2, 32, 0x0005, 0, 42, 52, 2, 2]),
        words(&[55, neg(-7), 55, 0, 55, 0, 55, neg(-20)]),
        words(&[2, 1, 1, 2, 0]),
        words(&[2, 1, 2, 2, 1]),
        words(&[1, 1, 1, 1]),
    ]
    .concat()
}

fn extension(subtable: Vec<u8>) -> Vec<u8> {
    extension_in_format(1, subtable)
}

/// `extension_in_format` wraps a pair subtable in an extension subtable of the given format.
/// Only format 1 exists.
fn extension_in_format(format: u16, subtable: Vec<u8>) -> Vec<u8> {
    let mut extension = words(&[format, 2, 0, 8]);
    extension.extend(subtable);
    extension
}

/// `lookup` writes a lookup of one kind with its subtables after the header.
fn lookup(kind: u16, subtables: Vec<Vec<u8>>) -> Vec<u8> {
    let mut offset = 6 + 2 * subtables.len();
    let mut lookup = words(&[kind, 0, subtables.len() as u16]);
    for subtable in &subtables {
        lookup.extend(words(&[offset as u16]));
        offset += subtable.len();
    }
    lookup.extend(subtables.concat());
    lookup
}
