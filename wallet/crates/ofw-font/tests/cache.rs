//! These tests check that the glyph cache draws each glyph once per face and size, and places
//! each mask on the baseline.

use ofw_font::{Font, GlyphCache, Mask, REGULAR, SEMIBOLD};

const BODY: f32 = 13.0;

fn ink(mask: &Mask) -> u32 {
    mask.alpha.iter().map(|&alpha| u32::from(alpha)).sum()
}

#[test]
fn a_mask_is_drawn_once_per_face_and_size() {
    let (regular, semibold) = (
        Font::parse(REGULAR).unwrap(),
        Font::parse(SEMIBOLD).unwrap(),
    );
    let h = regular.glyph('H');
    let mut cache = GlyphCache::new();
    let first: *const Mask = cache.mask(&regular, h, BODY);
    let again: *const Mask = cache.mask(&regular, h, BODY);
    assert_eq!(first, again, "the second call draws the glyph again");
    let light = ink(cache.mask(&regular, h, BODY));
    let heavy = ink(cache.mask(&semibold, semibold.glyph('H'), BODY));
    assert!(
        heavy > light,
        "SemiBold drew {heavy} of ink and Regular {light}"
    );
    let retina = cache.mask(&regular, h, 2.0 * BODY);
    assert!(
        ink(retina) > 3 * light,
        "the 2x mask has {} of ink",
        ink(retina)
    );
}

#[test]
fn a_mask_sits_on_the_baseline() {
    let font = Font::parse(REGULAR).unwrap();
    let mut cache = GlyphCache::new();
    let h = cache.glyph(&font, font.glyph('H'), BODY);
    let bottom = h.top + h.mask.height as i32;
    assert!(
        h.top < -8 && h.top > -11,
        "H starts {} px above the baseline",
        -h.top
    );
    assert!(
        bottom == 0 || bottom == 1,
        "H ends {bottom} px below the baseline"
    );
    let p = cache.glyph(&font, font.glyph('p'), BODY);
    assert!(
        p.top + p.mask.height as i32 > 2,
        "the descender of p stays above the baseline"
    );
}

#[test]
fn a_space_and_a_bad_size_draw_nothing() {
    let font = Font::parse(REGULAR).unwrap();
    let mut cache = GlyphCache::new();
    assert!(cache.mask(&font, font.glyph(' '), BODY).alpha.is_empty());
    for px in [0.0, -BODY, f32::NAN, f32::INFINITY, 1e9] {
        let mask = cache.mask(&font, font.glyph('H'), px);
        assert!(mask.alpha.is_empty(), "{px} px drew a mask");
    }
}
