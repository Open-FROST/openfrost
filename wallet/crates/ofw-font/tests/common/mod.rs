//! This module builds tiny TrueType fonts byte by byte, so tests reach the formats and limits
//! the bundled faces never touch. Each test file uses only part of the module.

#![allow(dead_code)]

mod glyphs;
pub mod review;
mod tables;

pub use tables::*;

use ofw_font::GlyphId;

pub const SQUARE: GlyphId = GlyphId(1);
pub const SECOND: GlyphId = GlyphId(2);
pub const MOVED: GlyphId = GlyphId(3);
pub const SELF_NESTED: GlyphId = GlyphId(4);
pub const ROUND: GlyphId = GlyphId(5);
pub const HALF: GlyphId = GlyphId(6);
pub const SQUASHED: GlyphId = GlyphId(7);
pub const SHEARED: GlyphId = GlyphId(8);
pub const POLE: GlyphId = GlyphId(9);
pub const CROWD: GlyphId = GlyphId(10);
pub const CROWD_AND_SQUARE: GlyphId = GlyphId(11);
pub const TWO_CROWDS: GlyphId = GlyphId(12);
pub const MANY_SQUARES: GlyphId = GlyphId(13);
pub const ZIGZAG: GlyphId = GlyphId(14);
pub const BEARING: GlyphId = GlyphId(15);
pub const ATTACHED: GlyphId = GlyphId(16);
pub const HOLLOW: GlyphId = GlyphId(17);
pub const HOLLOW_AND_SQUARE: GlyphId = GlyphId(18);
pub const GLYPHS: u16 = 19;
pub const ADVANCE: u16 = 600;
/// This is one more component than a glyph may hold.
pub const TOO_MANY_COMPONENTS: u16 = 1025;
/// The moved glyph starts this far right of the pen, and its xMin and hmtx agree.
const MOVED_X: u16 = 600;
/// The bearing glyph's hmtx left side bearing, 100 units right of its xMin of 0.
const BEARING_LSB: u16 = 100;
pub fn words(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

pub fn neg(value: i16) -> u16 {
    value as u16
}

/// `build` makes a font from a cmap and any other tables, with every glyph below.
pub fn build(cmap: Vec<u8>, extra: Vec<(&'static [u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut hmtx = words(&[0, 0, ADVANCE, 0]);
    let mut bearings = [0; GLYPHS as usize - 2];
    bearings[usize::from(MOVED.0) - 2] = MOVED_X;
    bearings[usize::from(BEARING.0) - 2] = BEARING_LSB;
    hmtx.extend(words(&bearings));
    let mut tables = vec![
        (b"head", head_table()),
        (b"hhea", hhea_table()),
        (b"maxp", maxp_table()),
        (b"hmtx", hmtx),
        (b"cmap", cmap),
    ];
    tables.extend(glyph_tables());
    tables.extend(extra);
    sfnt(&tables)
}

/// `build_with_zero_advance_bearing` gives [`BEARING`] a zero advance in hmtx while keeping its
/// 100-unit left side bearing and zero xMin.
pub fn build_with_zero_advance_bearing(cmap: Vec<u8>) -> Vec<u8> {
    let mut hhea = hhea_table();
    hhea[34..36].copy_from_slice(&GLYPHS.to_be_bytes());
    let mut hmtx = words(&[0, 0]);
    for id in 1..GLYPHS {
        let advance = if id == BEARING.0 { 0 } else { ADVANCE };
        let bearing = match GlyphId(id) {
            MOVED => MOVED_X,
            BEARING => BEARING_LSB,
            _ => 0,
        };
        hmtx.extend(words(&[advance, bearing]));
    }
    let mut tables = vec![
        (b"head", head_table()),
        (b"hhea", hhea),
        (b"maxp", maxp_table()),
        (b"hmtx", hmtx),
        (b"cmap", cmap),
    ];
    tables.extend(glyph_tables());
    sfnt(&tables)
}

/// `sfnt` writes a table directory and the tables after it, each padded to four bytes.
fn sfnt(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut head = words(&[1, 0, tables.len() as u16, 0, 0, 0]);
    let mut body = Vec::new();
    for (tag, data) in tables {
        let offset = 12 + 16 * tables.len() + body.len();
        head.extend(*tag);
        head.extend([0; 4]);
        head.extend((offset as u32).to_be_bytes());
        head.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    head.extend(body);
    head
}

fn head_table() -> Vec<u8> {
    let mut head = vec![0; 54];
    head[..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    head[50..52].copy_from_slice(&1u16.to_be_bytes());
    head
}

/// The descender is negative, below the baseline, in a well-formed font.
pub const DESCENDER: i16 = -200;

/// `maxp_table` writes version 1.0, the version TrueType outlines need. The parser reads only
/// the glyph count.
fn maxp_table() -> Vec<u8> {
    let mut maxp = words(&[1, 0, GLYPHS]);
    maxp.resize(32, 0);
    maxp
}

fn hhea_table() -> Vec<u8> {
    let mut hhea = words(&[1, 0, 800, neg(DESCENDER), 0]);
    hhea.resize(34, 0);
    hhea.extend(words(&[2]));
    hhea
}

fn glyph_tables() -> [(&'static [u8; 4], Vec<u8>); 2] {
    let (mut loca, mut glyf) = (Vec::new(), Vec::new());
    for glyph in glyphs::glyphs() {
        loca.extend((glyf.len() as u32).to_be_bytes());
        glyf.extend(glyph);
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    [(b"loca", loca), (b"glyf", glyf)]
}
