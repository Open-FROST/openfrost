//! These helpers vary individual tables and glyphs for regression tests.

use super::*;

pub fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes(bytes[at..at + 2].try_into().unwrap())
}

pub fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

pub fn record(bytes: &[u8], tag: &[u8; 4]) -> usize {
    (12..12 + 16 * usize::from(u16_at(bytes, 4)))
        .step_by(16)
        .find(|&at| &bytes[at..at + 4] == tag)
        .unwrap()
}

pub fn table(bytes: &[u8], tag: &[u8; 4]) -> usize {
    u32_at(bytes, record(bytes, tag) + 8)
}

pub fn glyph_at(bytes: &[u8], glyph: GlyphId) -> usize {
    table(bytes, b"glyf") + u32_at(bytes, table(bytes, b"loca") + 4 * usize::from(glyph.0))
}

pub fn replace_glyph(glyph: GlyphId, data: Vec<u8>) -> Vec<u8> {
    let bytes = build(unicode_12(), Vec::new());
    let mut tables = Vec::new();
    for at in (12..12 + 16 * usize::from(u16_at(&bytes, 4))).step_by(16) {
        let tag: &[u8; 4] = bytes[at..at + 4].try_into().unwrap();
        let start = u32_at(&bytes, at + 8);
        tables.push((tag, bytes[start..start + u32_at(&bytes, at + 12)].to_vec()));
    }
    let mut glyphs = glyphs::glyphs();
    glyphs[usize::from(glyph.0)] = data;
    let (mut loca, mut glyf) = (Vec::new(), Vec::new());
    for glyph in glyphs {
        loca.extend((glyf.len() as u32).to_be_bytes());
        glyf.extend(glyph);
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    for (tag, data) in &mut tables {
        if *tag == b"glyf" {
            *data = glyf.clone();
        } else if *tag == b"loca" {
            *data = loca.clone();
        }
    }
    sfnt(&tables)
}

pub fn many_gpos_lookups(skipped: usize, pairs: usize) -> Vec<u8> {
    let pair = words(&[1, 12, 4, 0, 1, 18, 1, 1, 1, 1, 2, neg(-1)]);
    let count = skipped + pairs;
    let lookups: Vec<_> = (0..count)
        .map(|i| match i < skipped {
            true if i % 2 == 0 => words(&[8, 0, 1, 8, 1]),
            true => words(&[2, 0, 0]),
            false => [words(&[2, 0, 1, 8]), pair.clone()].concat(),
        })
        .collect();
    gpos_lookups(lookups)
}

/// `gpos_lookups` writes a kern feature that names every supplied lookup.
pub fn gpos_lookups(lookups: Vec<Vec<u8>>) -> Vec<u8> {
    let count = lookups.len();
    let mut features = words(&[1]);
    features.extend(b"kern");
    features.extend(words(&[8, 0, count as u16]));
    features.extend(words(&(0..count as u16).collect::<Vec<_>>()));
    let mut list = words(&[count as u16]);
    let mut offset = 2 + 2 * count;
    for lookup in &lookups {
        list.extend(words(&[offset as u16]));
        offset += lookup.len();
    }
    list.extend(lookups.concat());
    [
        words(&[1, 0, 0, 10, 10 + features.len() as u16]),
        features,
        list,
    ]
    .concat()
}

/// `gpos_pair_lookup` writes one format 1 subtable for each supplied pair.
pub fn gpos_pair_lookup(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
    let header = 6 + 2 * pairs.len();
    let mut lookup = words(&[2, 0, pairs.len() as u16]);
    for i in 0..pairs.len() {
        lookup.extend(words(&[(header + 24 * i) as u16]));
    }
    for &(left, right, value) in pairs {
        lookup.extend(words(&[1, 12, 4, 0, 1, 18]));
        lookup.extend(words(&[1, 1, left, 1, right, neg(value)]));
    }
    lookup
}

pub fn one_kern_pair(coverage: u16, left: u16, right: u16, value: i16) -> Vec<u8> {
    words(&[0, 1, 0, 20, coverage, 1, 6, 0, 0, left, right, neg(value)])
}
