//! These tests build tiny fonts byte by byte, to reach the formats the bundled faces don't use.
//! These are cmap format 12, the old kern table, GPOS extension lookups and composite glyphs.

use ofw_font::{Font, FontError, GlyphCache, GlyphId};

const SQUARE: GlyphId = GlyphId(1);
const SECOND: GlyphId = GlyphId(2);
const COMPOSITE: GlyphId = GlyphId(3);
const SELF_NESTED: GlyphId = GlyphId(4);
const ROUND: GlyphId = GlyphId(5);
const GLYPHS: u16 = 6;
const ADVANCE: u16 = 600;
/// At 100 px and 1000 units to the em, one pixel holds ten font units.
const PX: f32 = 100.0;

fn words(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

fn neg(value: i16) -> u16 {
    value as u16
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

fn hhea_table() -> Vec<u8> {
    let mut hhea = words(&[1, 0, 800, neg(-200), 0]);
    hhea.resize(34, 0);
    hhea.extend(words(&[2]));
    hhea
}

/// Glyph 1 and 2 are squares, glyph 3 is glyph 1 moved right, glyph 4 contains itself, and
/// glyph 5 is a round shape made only of off-curve points.
fn glyphs() -> Vec<Vec<u8>> {
    let mut square = words(&[1, 0, 0, 500, 500, 3, 0]);
    square.extend([1; 4]);
    square.extend(words(&[0, 500, 0, neg(-500), 0, 0, 500, 0]));
    let composite = words(&[neg(-1), 600, 0, 1100, 500, 0x0003, 1, 600, 0]);
    let nested = words(&[neg(-1), 0, 0, 0, 0, 0x0003, 4, 0, 0]);
    let mut round = words(&[1, 0, 0, 500, 500, 3, 0]);
    round.extend([0; 4]);
    round.extend(words(&[
        250,
        250,
        neg(-250),
        neg(-250),
        0,
        250,
        250,
        neg(-250),
    ]));
    vec![Vec::new(), square.clone(), square, composite, nested, round]
}

fn glyph_tables() -> [(&'static [u8; 4], Vec<u8>); 2] {
    let (mut loca, mut glyf) = (Vec::new(), Vec::new());
    for glyph in glyphs() {
        loca.extend((glyf.len() as u32).to_be_bytes());
        glyf.extend(glyph);
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    [(b"loca", loca), (b"glyf", glyf)]
}

fn cmap_12() -> Vec<u8> {
    let groups = [(0x41, 0x42, 1), (0x1F600, 0x1F600, 3)];
    let mut cmap = words(&[0, 1, 3, 10, 0, 12, 12, 0]);
    cmap.extend(((16 + 12 * groups.len()) as u32).to_be_bytes());
    cmap.extend(0u32.to_be_bytes());
    cmap.extend((groups.len() as u32).to_be_bytes());
    for (start, end, glyph) in groups {
        for value in [start, end, glyph] {
            cmap.extend(u32::to_be_bytes(value));
        }
    }
    cmap
}

/// `cmap_4` maps A and B through the glyph array, at the place an idRangeOffset gives.
fn cmap_4() -> Vec<u8> {
    let mut cmap = words(&[0, 1, 3, 1, 0, 12]);
    cmap.extend(words(&[4, 36, 0, 4, 4, 1, 0]));
    cmap.extend(words(&[0x42, 0xFFFF, 0, 0x41, 0xFFFF, 0, 1, 4, 0, 1, 2]));
    cmap
}

fn kern_table() -> Vec<u8> {
    words(&[0, 1, 0, 20, 0x0001, 1, 6, 0, 0, 1, 2, neg(-50)])
}

/// `gpos_table` holds two kerning lookups. The first is an extension that wraps a pair list
/// (format 1), and the second kerns by class (format 2).
fn gpos_table() -> Vec<u8> {
    let pairs = words(&[1, 12, 4, 0, 1, 18, 1, 1, 1, 1, 2, neg(-30)]);
    let mut extension = words(&[1, 2, 0, 8]);
    extension.extend(pairs);
    let classes = words(&[
        2,
        24,
        4,
        0,
        34,
        44,
        2,
        2,
        0,
        0,
        0,
        neg(-20),
        2,
        1,
        2,
        2,
        0,
        2,
        1,
        2,
        2,
        1,
        1,
        1,
        1,
        1,
    ]);
    let mut features = words(&[1]);
    features.extend(b"kern");
    features.extend(words(&[8, 0, 2, 0, 1]));
    let (first, second) = (lookup(9, extension), lookup(2, classes));
    let mut list = words(&[2, 6, 6 + first.len() as u16]);
    list.extend(first);
    list.extend(second);
    let mut gpos = words(&[1, 0, 0, 10, 10 + features.len() as u16]);
    gpos.extend(features);
    gpos.extend(list);
    gpos
}

fn lookup(kind: u16, subtable: Vec<u8>) -> Vec<u8> {
    let mut lookup = words(&[kind, 0, 1, 8]);
    lookup.extend(subtable);
    lookup
}

fn build(cmap: Vec<u8>, extra: Vec<(&'static [u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut hmtx = words(&[0, 0, ADVANCE, 0]);
    hmtx.extend(words(&[0; GLYPHS as usize - 2]));
    let mut tables = vec![
        (b"head", head_table()),
        (b"hhea", hhea_table()),
        (b"maxp", words(&[0, 0x5000, GLYPHS])),
        (b"hmtx", hmtx),
        (b"cmap", cmap),
    ];
    tables.extend(glyph_tables());
    tables.extend(extra);
    sfnt(&tables)
}

#[test]
fn format_12_maps_astral_characters() {
    let bytes = build(cmap_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.glyph('A'), SQUARE);
    assert_eq!(font.glyph('B'), SECOND);
    assert_eq!(font.glyph('\u{1F600}'), COMPOSITE);
    assert_eq!(font.glyph('C'), GlyphId::NOTDEF);
}

#[test]
fn format_4_maps_through_its_glyph_array() {
    let bytes = build(cmap_4(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.glyph('A'), SQUARE);
    assert_eq!(font.glyph('B'), SECOND);
    assert_eq!(font.glyph('C'), GlyphId::NOTDEF);
    assert_eq!(font.glyph('\u{FFFF}'), GlyphId::NOTDEF);
}

#[test]
fn advances_past_the_metrics_repeat_the_last_advance() {
    let bytes = build(cmap_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.advance(GlyphId::NOTDEF), 0.0);
    assert_eq!(font.advance(SQUARE), f32::from(ADVANCE));
    assert_eq!(font.advance(ROUND), f32::from(ADVANCE));
    assert_eq!(font.advance(GlyphId(GLYPHS)), 0.0);
}

#[test]
fn the_kern_table_kerns_its_pairs() {
    let bytes = build(cmap_12(), vec![(b"kern", kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -50.0);
    assert_eq!(font.kerning(SECOND, SQUARE), 0.0);
}

#[test]
fn gpos_reads_extensions_and_classes_and_wins_over_kern() {
    let extra = vec![(b"kern", kern_table()), (b"GPOS", gpos_table())];
    let bytes = build(cmap_12(), extra);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -30.0);
    assert_eq!(font.kerning(SECOND, SQUARE), -20.0);
    assert_eq!(font.kerning(SQUARE, SQUARE), 0.0);
}

#[test]
fn a_composite_places_its_component() {
    let bytes = build(cmap_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    let mut cache = GlyphCache::new();
    let square = cache.glyph(&font, SQUARE, PX);
    let (place, ink) = ((square.left, square.top), square.mask.alpha.clone());
    assert_eq!(place, (0, -50));
    assert!(ink.iter().all(|&alpha| alpha == u8::MAX));
    let moved = cache.glyph(&font, COMPOSITE, PX);
    assert_eq!((moved.left, moved.top), (60, -50));
    assert_eq!(moved.mask.alpha, ink);
}

#[test]
fn a_glyph_that_contains_itself_draws_nothing() {
    let bytes = build(cmap_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    let mut cache = GlyphCache::new();
    let mask = cache.mask(&font, SELF_NESTED, PX);
    assert_eq!((mask.width, mask.height), (0, 0));
}

#[test]
fn a_contour_of_off_curve_points_is_filled() {
    let bytes = build(cmap_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    let mut cache = GlyphCache::new();
    let mask = cache.mask(&font, ROUND, PX);
    let centre = (mask.height / 2 * mask.width + mask.width / 2) as usize;
    assert_eq!(mask.alpha[centre], u8::MAX);
    assert_eq!(mask.alpha[0], 0, "the corner lies outside the curve");
}

#[test]
fn broken_fonts_say_what_is_wrong() {
    let cff = [b"OTTO".as_slice(), &[0; 8]].concat();
    assert!(matches!(Font::parse(&cff), Err(FontError::Unsupported(_))));
    let mut bad_magic = build(cmap_12(), Vec::new());
    let magic = bad_magic
        .windows(4)
        .position(|w| w == [0x5F, 0x0F, 0x3C, 0xF5]);
    bad_magic[magic.unwrap()] = 0;
    assert!(matches!(
        Font::parse(&bad_magic),
        Err(FontError::Invalid(_))
    ));
    let mut tables = build(cmap_12(), Vec::new());
    let glyf = tables.windows(4).position(|w| w == b"glyf").unwrap();
    tables[glyf..glyf + 4].copy_from_slice(b"xxxx");
    assert_eq!(
        Font::parse(&tables).err(),
        Some(FontError::MissingTable("glyf"))
    );
}
