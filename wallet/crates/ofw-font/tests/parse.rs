//! These tests read the bundled Inter faces, and check that a broken font gives an error and
//! never a panic.

use ofw_font::{display_safe, layout_line, Font, GlyphCache, GlyphId, Mask, REGULAR, SEMIBOLD};

/// This is the size the outline test draws at, big enough that the counter of an O spans many
/// pixels.
const BIG: f32 = 200.0;
const HALF_INK: u8 = 128;
const INTER_GLYPHS: u16 = 2937;
const REGULAR_KERN_SAMPLES: [(char, char, f32); 9] = [
    ('A', 'V', -140.0),        // lookup 1, subtable 1
    ('T', 'e', -160.0),        // lookup 1, subtable 1
    ('T', 'o', -160.0),        // lookup 1, subtable 1
    ('Y', 'o', -157.0),        // lookup 1, subtable 1
    ('&', 'V', -128.0),        // lookup 1, subtable 0
    ('&', '"', -69.0),         // lookup 2, subtable 0
    ('7', '.', -256.0),        // lookup 2, subtable 1
    ('"', ',', -168.0),        // lookup 2, subtable 1
    (',', '\u{0300}', -279.0), // lookup 3, subtable 0
];
const SEMIBOLD_KERN_SAMPLES: [(char, char, f32); 9] = [
    ('A', 'V', -154.0),        // lookup 1, subtable 1
    ('T', 'e', -160.0),        // lookup 1, subtable 1
    ('T', 'o', -160.0),        // lookup 1, subtable 1
    ('Y', 'o', -202.0),        // lookup 1, subtable 1
    ('&', 'V', -128.0),        // lookup 1, subtable 0
    ('&', '"', -69.0),         // lookup 2, subtable 0
    ('7', '.', -256.0),        // lookup 2, subtable 1
    ('"', ',', -178.0),        // lookup 2, subtable 1
    (',', '\u{0300}', -279.0), // lookup 3, subtable 0
];

fn faces() -> [Font<'static>; 2] {
    [
        Font::parse(REGULAR).expect("the Regular face parses"),
        Font::parse(SEMIBOLD).expect("the SemiBold face parses"),
    ]
}

/// `ink_runs` counts the runs of ink along a row of a mask.
fn ink_runs(mask: &Mask, row: u32) -> usize {
    let start = (row * mask.width) as usize;
    let pixels = &mask.alpha[start..start + mask.width as usize];
    let mut runs = 0;
    let mut inked = false;
    for &alpha in pixels {
        let now = alpha >= HALF_INK;
        if now && !inked {
            runs += 1;
        }
        inked = now;
    }
    runs
}

#[test]
fn the_bundled_faces_parse() {
    for font in faces() {
        assert_eq!(font.units_per_em(), 2048);
        assert_eq!(font.glyph_count(), INTER_GLYPHS);
        assert!(font.advance(GlyphId::NOTDEF) > 0.0);
        let metrics = font.line_metrics(13.0);
        assert!(metrics.ascent > 0.0 && metrics.descent > 0.0, "{metrics:?}");
    }
}

#[test]
fn bitcoin_accents_and_the_lozenge_have_glyphs() {
    for font in faces() {
        for c in ['₿', 'é', '◊', '…'] {
            assert_ne!(font.glyph(c), GlyphId::NOTDEF, "{c} has no glyph");
        }
    }
}

fn latin_1_and_extended_a() -> impl Iterator<Item = char> {
    ('\u{20}'..='\u{7E}').chain('\u{A0}'..='\u{17F}')
}

#[test]
fn latin_1_and_latin_extended_a_lack_only_soft_hyphen_and_deprecated_n() {
    for font in faces() {
        let missing: Vec<char> = latin_1_and_extended_a()
            .filter(|&c| font.glyph(c) == GlyphId::NOTDEF)
            .collect();
        assert_eq!(missing, ['\u{00AD}', '\u{0149}']);
    }
}

#[test]
fn display_safe_gives_glyphs_for_latin_1_and_latin_extended_a() {
    for font in faces() {
        for c in latin_1_and_extended_a() {
            let safe = display_safe(&c.to_string(), 16);
            assert!(!safe.is_empty());
            for shown in safe.chars() {
                assert_ne!(
                    font.glyph(shown),
                    GlyphId::NOTDEF,
                    "U+{:04X} shows U+{:04X} without a glyph",
                    u32::from(c),
                    u32::from(shown)
                );
            }
        }
    }
}

#[test]
fn kerning_matches_coretext_samples_in_both_faces() {
    let [regular, semibold] = faces();
    let cases = [
        (&regular, REGULAR_KERN_SAMPLES),
        (&semibold, SEMIBOLD_KERN_SAMPLES),
    ];
    for (font, samples) in cases {
        for (left, right, expected) in samples {
            let actual = font.kerning(font.glyph(left), font.glyph(right));
            assert_eq!(actual, expected, "{left}{right}");
        }
    }
}

#[test]
fn a_character_outside_the_font_maps_to_notdef() {
    let font = Font::parse(REGULAR).unwrap();
    assert_eq!(font.glyph('中'), GlyphId::NOTDEF);
    assert_eq!(font.glyph('\u{1F600}'), GlyphId::NOTDEF);
}

#[test]
fn the_outline_of_o_has_two_contours() {
    let font = Font::parse(REGULAR).unwrap();
    let scale = BIG / f32::from(font.units_per_em());
    // The outline is in font units with y pointing down from the baseline, so this scales the
    // outline and moves the baseline near the bottom of the mask. An O stands about 0.7 em tall.
    let baseline = 0.9 * BIG;
    let path = font
        .outline(font.glyph('O'))
        .map(|x, y| (x * scale, y * scale + baseline));
    let mask = Mask::from_path(&path, BIG as u32, BIG as u32).unwrap();
    let middle = (baseline - 0.35 * BIG) as u32;
    assert_eq!(
        ink_runs(&mask, middle),
        2,
        "an O crosses its middle row twice"
    );
}

#[test]
fn a_and_v_kern_closer_together() {
    for font in faces() {
        let kern = font.kerning(font.glyph('A'), font.glyph('V'));
        assert!(kern < 0.0, "AV kerns by {kern}");
        assert_eq!(font.kerning(font.glyph('n'), font.glyph('t')), 0.0);
    }
}

#[test]
fn every_glyph_has_an_advance_and_a_mask() {
    let font = Font::parse(REGULAR).unwrap();
    let mut cache = GlyphCache::new();
    for id in 0..font.glyph_count() {
        assert!(font.advance(GlyphId(id)) >= 0.0);
        let mask = cache.mask(&font, GlyphId(id), 13.0);
        assert_eq!(mask.alpha.len(), (mask.width * mask.height) as usize);
    }
    // Unhinted stems at 13 px straddle two pixels, so full ink shows only at a larger size.
    let big = cache.mask(&font, font.glyph('H'), 40.0);
    assert!(big.alpha.contains(&u8::MAX));
}

#[test]
fn a_truncated_font_gives_an_error() {
    for len in [0, 3, 11, 12, 100, 1000, REGULAR.len() / 2] {
        assert!(Font::parse(&REGULAR[..len]).is_err(), "{len} bytes parsed");
    }
}

#[test]
fn no_prefix_of_the_font_panics() {
    let mut len = 0;
    while len < REGULAR.len() {
        if let Ok(font) = Font::parse(&REGULAR[..len]) {
            exercise(&font);
        }
        len += if len < 4096 { 1 } else { 997 };
    }
}

#[test]
fn corrupt_bytes_never_panic() {
    let mut state: u32 = 0x5EED;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize
    };
    for _ in 0..300 {
        let mut bytes = REGULAR.to_vec();
        for _ in 0..8 {
            let at = next() % bytes.len();
            bytes[at] = next() as u8;
        }
        if let Ok(font) = Font::parse(&bytes) {
            exercise(&font);
        }
    }
}

/// `exercise` reads every part of a font that parsed, so a corrupt table shows up as a panic.
fn exercise(font: &Font) {
    let mut cache = GlyphCache::new();
    layout_line(font, "e\u{301}x", 16.0);
    for c in ['A', 'V', 'O', 'é', '₿', '◊', '\u{10000}'] {
        let id = font.glyph(c);
        font.advance(id);
        font.kerning(id, font.glyph('V'));
        font.outline(id);
        cache.mask(font, id, 16.0);
    }
}
