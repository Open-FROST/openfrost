//! These tests read tiny fonts built byte by byte, to reach the cmap, kern and GPOS formats the
//! bundled faces don't use.

mod common;

use common::*;
use ofw_font::{ellipsize, layout_line, wrap, Font, FontError, GlyphId};

#[test]
fn format_12_maps_astral_characters() {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.glyph('A'), SQUARE);
    assert_eq!(font.glyph('B'), SECOND);
    assert_eq!(font.glyph('\u{1F600}'), MOVED);
    assert_eq!(font.glyph('C'), GlyphId::NOTDEF);
}

#[test]
fn format_4_maps_through_its_glyph_array() {
    let bytes = build(cmap(&[(3, 1, format_4([1, 2]))]), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.glyph('A'), SQUARE);
    assert_eq!(font.glyph('B'), SECOND);
    assert_eq!(font.glyph('C'), GlyphId::NOTDEF);
    assert_eq!(font.glyph('\u{FFFF}'), GlyphId::NOTDEF);
}

#[test]
fn format_12_wins_over_format_4_listed_first() {
    let both = cmap(&[(3, 1, format_4([2, 1])), (3, 10, format_12())]);
    let font_bytes = build(both, Vec::new());
    let font = Font::parse(&font_bytes).unwrap();
    assert_eq!(font.glyph('A'), SQUARE);
    assert_eq!(font.glyph('B'), SECOND);
}

#[test]
fn advances_past_the_metrics_repeat_the_last_advance() {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.advance(GlyphId::NOTDEF), 0.0);
    assert_eq!(font.advance(SQUARE), f32::from(ADVANCE));
    assert_eq!(font.advance(ROUND), f32::from(ADVANCE));
    assert_eq!(font.advance(GlyphId(GLYPHS)), 0.0);
}

#[test]
fn the_kern_table_kerns_plain_pairs_only() {
    let bytes = build(unicode_12(), vec![(b"kern", kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(
        font.kerning(SQUARE, SECOND),
        -50.0,
        "a cross-stream pair counted"
    );
    assert_eq!(font.kerning(SECOND, SQUARE), 0.0);
}

#[test]
fn an_override_kern_subtable_replaces_the_sum() {
    let bytes = build(unicode_12(), vec![(b"kern", override_kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -80.0);
    assert_eq!(font.kerning(SECOND, SQUARE), -10.0);
}

#[test]
fn line_metrics_never_go_negative() {
    let mut bytes = build(unicode_12(), Vec::new());
    let descender = neg(DESCENDER).to_be_bytes();
    let at = bytes.windows(2).position(|w| w == descender).unwrap();
    bytes[at..at + 2].copy_from_slice(&200u16.to_be_bytes());
    let font = Font::parse(&bytes).unwrap();
    let metrics = font.line_metrics(1000.0);
    assert_eq!(metrics.descent, 0.0);
    assert_eq!(metrics.height(), 800.0);
}

#[test]
fn a_kern_subtable_ends_where_its_length_says() {
    let bytes = build(unicode_12(), vec![(b"kern", lying_kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(
        font.kerning(GlyphId(0), GlyphId(20)),
        0.0,
        "a header read as a pair"
    );
    assert_eq!(font.kerning(GlyphId(3), GlyphId(3)), -9.0);
}

#[test]
fn only_the_real_last_kern_subtable_runs_to_the_end() {
    let bytes = build(unicode_12(), vec![(b"kern", long_kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(
        font.kerning(GlyphId(0), GlyphId(14)),
        0.0,
        "a header read as a pair"
    );
}

#[test]
fn gpos_takes_the_first_subtable_and_adds_up_lookups() {
    let extra = vec![(b"kern", kern_table()), (b"GPOS", gpos_table())];
    let bytes = build(unicode_12(), extra);
    let font = Font::parse(&bytes).unwrap();
    // The first lookup gives -30 and ignores its second subtable's -99. The class lookup adds
    // -7, read past an x placement of 55.
    assert_eq!(font.kerning(SQUARE, SECOND), -37.0);
    assert_eq!(font.kerning(SECOND, SQUARE), -20.0);
    assert_eq!(font.kerning(SQUARE, SQUARE), 0.0);
}

#[test]
fn gpos_ignores_a_lookup_past_the_lookup_count() {
    let bytes = build(unicode_12(), vec![(b"GPOS", gpos_with_hidden_lookup())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -30.0);
}

#[test]
fn gpos_ignores_an_extension_in_an_unknown_format() {
    let bytes = build(unicode_12(), vec![(b"GPOS", gpos_with_unknown_extension())]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), 0.0);
}

#[test]
fn ellipsize_measures_the_text_it_returns() {
    // At 1000 px one pixel is one font unit. "A …" is 1500 px wide and fits, but dropping the
    // space gives "A…", which kerning makes 1700 px wide.
    let bytes = build(unicode_12(), vec![(b"kern", kern_table())]);
    let font = Font::parse(&bytes).unwrap();
    let (px, max) = (1000.0, 1600.0);
    let shown = ellipsize(&font, "A BB", px, max);
    let width = layout_line(&font, &shown, px).width;
    assert!(width <= max, "{shown:?} is {width} px wide");
    assert_eq!(shown, "…");
}

#[test]
fn wrap_gives_one_empty_line_for_empty_text() {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(wrap(&font, "", 1000.0, 1000.0), [""]);
}

#[test]
fn broken_fonts_say_what_is_wrong() {
    let cff = [b"OTTO".as_slice(), &[0; 8]].concat();
    assert!(matches!(Font::parse(&cff), Err(FontError::Unsupported(_))));
    let mut bad_magic = build(unicode_12(), Vec::new());
    let magic = [0x5F, 0x0F, 0x3C, 0xF5];
    let at = bad_magic.windows(4).position(|w| w == magic).unwrap();
    bad_magic[at] = 0;
    let error = Font::parse(&bad_magic).err();
    assert!(matches!(error, Some(FontError::Invalid(_))), "{error:?}");
    let mut tables = build(unicode_12(), Vec::new());
    let glyf = tables.windows(4).position(|w| w == b"glyf").unwrap();
    tables[glyf..glyf + 4].copy_from_slice(b"xxxx");
    let error = Font::parse(&tables).err();
    assert_eq!(error, Some(FontError::MissingTable("glyf")));
}
