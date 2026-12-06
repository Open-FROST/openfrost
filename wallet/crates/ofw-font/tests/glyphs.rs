//! These tests draw glyphs from tiny fonts built byte by byte, to check composites, the TrueType
//! curve rule and the limits on hostile glyphs.

mod common;

use common::*;
use ofw_font::{layout_line, Font, GlyphCache, GlyphId};

/// At 100 px and 1000 units to the em, one pixel holds ten font units.
const PX: f32 = 100.0;

/// `placed` gives a glyph's mask offset and size at [`PX`].
fn placed(glyph: GlyphId) -> (i32, i32, u32, u32) {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    let mut cache = GlyphCache::new();
    let drawn = cache.glyph(&font, glyph, PX);
    (drawn.left, drawn.top, drawn.mask.width, drawn.mask.height)
}

fn mask(glyph: GlyphId) -> (u32, Vec<u8>) {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    let mut cache = GlyphCache::new();
    let mask = cache.mask(&font, glyph, PX);
    (mask.width, mask.alpha.clone())
}

#[test]
fn a_composite_moves_its_component() {
    assert_eq!(placed(SQUARE), (0, -50, 50, 50));
    assert_eq!(placed(MOVED), (60, -50, 50, 50));
    let (_, square) = mask(SQUARE);
    assert!(square.iter().all(|&alpha| alpha == u8::MAX));
    assert_eq!(mask(MOVED).1, square);
}

#[test]
fn a_composite_scales_its_component() {
    // One scale of 0.5 after byte offsets of (10, 0).
    assert_eq!(placed(HALF), (1, -25, 25, 25));
    // Two scales keep the width and halve the height.
    assert_eq!(placed(SQUASHED), (0, -25, 50, 25));
    // A 2×2 shear of half of y into x leaves the offset of (0, 200) unchanged.
    assert_eq!(placed(SHEARED), (0, -70, 75, 50));
}

#[test]
fn a_component_attached_by_its_points_moves_onto_them() {
    assert_eq!(placed(ATTACHED), (0, -100, 100, 100));
}

#[test]
fn an_empty_component_leaves_the_others_drawn() {
    assert_eq!(placed(HOLLOW), (0, 0, 0, 0));
    assert_eq!(placed(HOLLOW_AND_SQUARE), (0, -50, 50, 50));
}

#[test]
fn the_left_side_bearing_places_the_outline() {
    // The outline starts at x = 0, but hmtx puts its left edge 100 units right of the pen.
    assert_eq!(placed(BEARING), (10, -50, 50, 50));
}

#[test]
fn a_zero_advance_mark_with_a_shifted_bearing_centres_over_its_base() {
    let bytes = build_with_zero_advance_bearing(cmap(&[(3, 1, format_4([SQUARE.0, BEARING.0]))]));
    let font = Font::parse(&bytes).unwrap();
    let scale = PX / f32::from(font.units_per_em());
    let mut cache = GlyphCache::new();
    let line = layout_line(&font, "AB", PX);
    let [base, mark] = [line.glyphs[0], line.glyphs[1]];
    assert_eq!((base.id, mark.id), (SQUARE, BEARING));
    assert_eq!(font.advance(mark.id), 0.0);
    let drawn = cache.glyph(&font, mark.id, PX);
    let ink_centre = mark.x + drawn.left as f32 + drawn.mask.width as f32 / 2.0;
    let base_centre = base.x + font.advance(base.id) * scale / 2.0;
    assert_eq!(ink_centre, base_centre);
}

#[test]
fn a_glyph_that_contains_itself_draws_nothing() {
    assert_eq!(placed(SELF_NESTED), (0, 0, 0, 0));
}

#[test]
fn off_curve_points_bend_the_outline() {
    // The four points form a diamond, but the curve runs through the midpoints of its sides.
    // It fills the middle and leaves out the diamond's tips, which lie more than 6 px beyond
    // the curve.
    let (width, alpha) = mask(ROUND);
    let at = |x: u32, y: u32| alpha[(y * width + x) as usize];
    assert_eq!(width, 50);
    assert_eq!(at(25, 25), u8::MAX);
    assert_eq!(at(25, 48), 0, "the bottom tip of the diamond is filled");
    assert_eq!(at(47, 25), 0, "the right tip of the diamond is filled");
    assert_eq!(at(0, 0), 0);
}

#[test]
fn a_glyph_taller_than_the_side_limit_draws_nothing() {
    // The pole is 1 px wide and 3000 px tall at this size.
    assert_eq!(placed(POLE), (0, 0, 0, 0));
}

#[test]
fn a_glyph_with_too_many_points_draws_nothing() {
    assert_eq!(placed(CROWD_AND_SQUARE), (0, -50, 50, 50));
    assert_eq!(placed(TWO_CROWDS), (0, 0, 0, 0));
}

#[test]
fn a_glyph_with_too_many_components_draws_nothing() {
    assert_eq!(placed(MANY_SQUARES), (0, 0, 0, 0));
}

#[test]
fn a_glyph_whose_edges_run_too_far_draws_nothing() {
    assert_eq!(placed(ZIGZAG), (0, 0, 0, 0));
}
