//! These tests cover parser, placement and wrapping regressions.

mod common;

use std::ops::RangeInclusive;

use common::review::*;
use common::*;
use ofw_font::{
    display_safe, layout_line, wrap, Font, FontError, Glyph, GlyphCache, GlyphId, Path,
};

const NARROW_ADVANCE_EM: f32 = 1.0 / 16.0;
const MAX_MARK_WIDTH_EM: f32 = 0.5;
const LINE_BOX_MARGIN_EM: f32 = 1.0 / 16.0;
const BODY_BAND_EM: RangeInclusive<f32> = 0.1..=0.4;
const MAX_BASE_OVERHANG_EM: f32 = 1.0 / 8.0;
const COMBINING: &[RangeInclusive<char>] = &[
    '\u{0300}'..='\u{036F}',
    '\u{0483}'..='\u{0487}',
    '\u{1AB0}'..='\u{1AFF}',
    '\u{1DC0}'..='\u{1DFF}',
    '\u{2DE0}'..='\u{2DFF}',
    '\u{A69E}'..='\u{A69F}',
];

#[test]
fn scaled_offsets_use_axis_lengths() {
    for (matrix, expected) in [
        ([0x4000, 0, 0x2000, 0x4000], (11, -70, 76, 50)),
        ([0x4000, 0x2000, 0, 0x4000], (10, -98, 50, 76)),
        ([0, 0x4000, 0xC000, 0], (-40, -70, 50, 50)),
        ([0x2000, 0, 0, 0x6000], (5, -105, 25, 75)),
        ([0xC000, 0, 0, 0xC000], (-40, -20, 50, 50)),
    ] {
        let mut bytes = build(unicode_12(), Vec::new());
        let at = glyph_at(&bytes, SHEARED);
        bytes[at + 14..at + 26].copy_from_slice(&words(&[
            100, 200, matrix[0], matrix[1], matrix[2], matrix[3],
        ]));
        let font = Font::parse(&bytes).unwrap();
        let mut cache = GlyphCache::new();
        let glyph = cache.glyph(&font, SHEARED, 100.0);
        assert_eq!(
            (glyph.left, glyph.top, glyph.mask.width, glyph.mask.height),
            expected
        );
    }
}

#[test]
fn conflicting_offset_flags_use_unscaled_offsets() {
    for flags in [0x0083, 0x1083, 0x1883] {
        let mut bytes = build(unicode_12(), Vec::new());
        let at = glyph_at(&bytes, SHEARED);
        bytes[at + 10..at + 12].copy_from_slice(&words(&[flags]));
        let font = Font::parse(&bytes).unwrap();
        let mut cache = GlyphCache::new();
        let glyph = cache.glyph(&font, SHEARED, 100.0);
        assert_eq!((glyph.left, glyph.top), (0, -70), "{flags:#x}");
    }
}

fn audit_mark_vertical(font: &Font, code: u32, drawn: &Glyph, em: f32) {
    let metrics = font.line_metrics(em);
    let margin = em * LINE_BOX_MARGIN_EM;
    let ink_high = -(drawn.top as f32);
    let ink_low = ink_high - drawn.mask.height as f32;
    assert!(
        ink_low >= -metrics.descent - margin && ink_high <= metrics.ascent + margin,
        "U+{code:04X} ink y {ink_low}..{ink_high} leaves the line box"
    );
    assert!(
        ink_high <= em * BODY_BAND_EM.start() || ink_low >= em * BODY_BAND_EM.end(),
        "U+{code:04X} ink y {ink_low}..{ink_high} enters the letter body"
    );
}

fn audit_kept_mark(font: &Font, c: char, drawn: &Glyph, em: f32) {
    let code = u32::from(c);
    assert!(
        drawn.mask.width as f32 <= em * MAX_MARK_WIDTH_EM,
        "U+{code:04X} is {} units wide",
        drawn.mask.width
    );
    audit_mark_vertical(font, code, drawn, em);
    let line = layout_line(font, &format!("i{c}"), em);
    let [base, mark] = [line.glyphs[0], line.glyphs[1]];
    let base_advance = font.advance(base.id);
    let ink_left = mark.x + drawn.left as f32;
    let ink_right = ink_left + drawn.mask.width as f32;
    let overhang = em * MAX_BASE_OVERHANG_EM;
    assert!(
        ink_left >= base.x - overhang && ink_right <= base.x + base_advance + overhang,
        "U+{code:04X} ink x {ink_left}..{ink_right} overhangs i's box"
    );
    let ink_centre = (ink_left + ink_right) / 2.0;
    let base_centre = base.x + base_advance / 2.0;
    assert!(
        (ink_centre - base_centre).abs() <= 1.0,
        "U+{code:04X} ink centre {ink_centre} vs base centre {base_centre}"
    );
}

fn audit_narrow_glyph(font: &Font, cache: &mut GlyphCache, c: char, id: GlyphId, em: f32) {
    let code = u32::from(c);
    let drawn = cache.glyph(font, id, em);
    if !drawn.mask.alpha.iter().any(|&alpha| alpha > 0) {
        assert_eq!(
            display_safe(&format!("a{c}"), 16),
            "a◊",
            "U+{code:04X} has no ink"
        );
        return;
    }
    let lead = display_safe(&format!("{c}a"), 16);
    assert!(lead.starts_with('◊'), "U+{code:04X} leads: {lead:?}");
    let pair = display_safe(&format!("a{c}{c}"), 16);
    assert!(
        pair.matches(c).count() <= 1,
        "U+{code:04X} stacks: {pair:?}"
    );
    let mixed = display_safe(&format!("a\u{0301}{c}"), 16);
    assert!(
        mixed.ends_with('◊'),
        "U+{code:04X} follows a mark: {mixed:?}"
    );
    if display_safe(&format!("a{c}"), 16) == format!("a{c}") {
        audit_kept_mark(font, c, drawn, em);
    }
}

fn audit_combining_advances(font: &Font) {
    for c in COMBINING.iter().cloned().flatten() {
        let id = font.glyph(c);
        if id != GlyphId::NOTDEF && display_safe(&format!("a{c}"), 16) == format!("a{c}") {
            assert_eq!(
                font.advance(id),
                0.0,
                "U+{:04X} has advance {}",
                u32::from(c),
                font.advance(id)
            );
        }
    }
}

#[test]
fn narrow_advance_characters_stay_visible_bounded_and_centred() {
    for bytes in [ofw_font::REGULAR, ofw_font::SEMIBOLD] {
        let font = Font::parse(bytes).unwrap();
        audit_combining_advances(&font);
        let em = f32::from(font.units_per_em());
        let mut cache = GlyphCache::new();
        let mut narrow = 0;
        for c in '\u{0}'..='\u{10FFFF}' {
            let id = font.glyph(c);
            if id == GlyphId::NOTDEF || font.advance(id) >= em * NARROW_ADVANCE_EM {
                continue;
            }
            narrow += 1;
            audit_narrow_glyph(&font, &mut cache, c, id, em);
        }
        assert!(narrow > 0);
    }
}

#[test]
fn hmtx_requires_every_trailing_bearing() {
    let original = build(unicode_12(), Vec::new());
    let at = record(&original, b"hmtx") + 12;
    let length = u32_at(&original, at);
    for truncated in [8, length - 2, length - 1] {
        let mut bytes = original.clone();
        bytes[at..at + 4].copy_from_slice(&(truncated as u32).to_be_bytes());
        assert_eq!(Font::parse(&bytes).err(), Some(FontError::Truncated));
    }
    assert!(Font::parse(&original).is_ok());
}

#[test]
fn skipped_gpos_lookups_do_not_use_the_kept_limit() {
    for (skipped, pairs, expected) in [(64, 1, -1.0), (64, 65, -64.0), (256, 1, 0.0)] {
        let bytes = build(
            unicode_12(),
            vec![(b"GPOS", many_gpos_lookups(skipped, pairs))],
        );
        let font = Font::parse(&bytes).unwrap();
        assert_eq!(font.kerning(SQUARE, SECOND), expected);
    }
}

#[test]
fn skipped_gpos_lookups_do_not_use_the_subtable_budget() {
    // Each skipped lookup holds a chained context rule with no positioning actions.
    let context = words(&[8, 0, 1, 8, 3, 0, 1, 12, 0, 0, 1, 1, 1]);
    let mut lookups = vec![context; 255];
    lookups.push(gpos_pair_lookup(&[(1, 2, -50), (2, 1, -30)]));
    let bytes = build(unicode_12(), vec![(b"GPOS", gpos_lookups(lookups))]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -50.0);
    assert_eq!(font.kerning(SECOND, SQUARE), -30.0);
}

#[test]
fn the_gpos_subtable_budget_keeps_pairs_already_read() {
    let mut pairs = vec![(1, 2, -50); 255];
    pairs.extend([(2, 1, -30), (1, 3, -90)]);
    let lookups = vec![gpos_pair_lookup(&pairs), gpos_pair_lookup(&[(1, 2, -99)])];
    let bytes = build(unicode_12(), vec![(b"GPOS", gpos_lookups(lookups))]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -50.0);
    assert_eq!(font.kerning(SECOND, SQUARE), -30.0);
    assert_eq!(font.kerning(SQUARE, MOVED), 0.0);
}

#[test]
fn a_repeat_past_the_point_count_rejects_the_glyph() {
    let mut glyph = words(&[1, 0, 0, 500, 500, 3, 0]);
    glyph.extend([0x09, 4]);
    glyph.extend(words(&[0, 500, 0, neg(-500), 0, 0, 500, 0]));
    let bytes = replace_glyph(SQUARE, glyph);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.outline(SQUARE), Path::new());
}

#[test]
fn stress_glyphs_encode_exactly_their_point_count() {
    let bytes = build(unicode_12(), Vec::new());
    for id in [CROWD, ZIGZAG] {
        let at = glyph_at(&bytes, id);
        let points = usize::from(u16_at(&bytes, at + 10)) + 1;
        let mut cursor = at + 14;
        let mut flags = 0;
        while flags < points {
            let flag = bytes[cursor];
            cursor += 1;
            flags += 1;
            if flag & 8 != 0 {
                flags += usize::from(bytes[cursor]);
                cursor += 1;
            }
        }
        assert_eq!(flags, points, "{id:?}");
        let font = Font::parse(&bytes).unwrap();
        assert_ne!(font.outline(id), Path::new());
    }
}

#[test]
fn wrap_keeps_a_word_that_fits_after_negative_kerning() {
    let kern = one_kern_pair(1, SECOND.0, SQUARE.0, -700);
    let bytes = build(unicode_12(), vec![(b"kern", kern)]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(layout_line(&font, "ABA", 1000.0).width, 1100.0);
    assert_eq!(wrap(&font, "ABA", 1000.0, 1150.0), ["ABA"]);
    assert_eq!(wrap(&font, "A ABA", 1000.0, 1150.0), ["A", "ABA"]);
    assert_eq!(wrap(&font, "ABA ABA", 1000.0, 1150.0), ["ABA", "ABA"]);
}
