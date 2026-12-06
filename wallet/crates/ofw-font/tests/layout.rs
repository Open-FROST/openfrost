//! These tests lay out text in the bundled faces, on one line and wrapped, and centre combining
//! marks over their base glyphs. They also cut a hostile label down to one safe line.

use ofw_font::{display_safe, ellipsize, layout_line, wrap, Font, GlyphCache, REGULAR, SEMIBOLD};

const BODY: f32 = 13.0;
const HALF_PIXEL: f32 = 0.5;
/// These are the widths of "Rent, December" at 13 px in Regular and SemiBold, recorded once from
/// this layout. The test allows 0.01 px either way, so a lost kerning pair fails the test.
/// CoreText gives 98.8774 px in Inter Regular and 100.6992 px in Inter SemiBold at 13 px.
const RENT_DECEMBER_REGULAR: f32 = 98.877;
const RENT_DECEMBER_SEMIBOLD: f32 = 100.699;
const ELLIPSIS: char = '…';

fn font() -> Font<'static> {
    Font::parse(REGULAR).expect("the Regular face parses")
}

fn width(font: &Font, text: &str) -> f32 {
    layout_line(font, text, BODY).width
}

#[test]
fn rent_december_keeps_its_recorded_width() {
    let cases = [
        ("Regular", REGULAR, RENT_DECEMBER_REGULAR),
        ("SemiBold", SEMIBOLD, RENT_DECEMBER_SEMIBOLD),
    ];
    for (name, bytes, expected) in cases {
        let font = Font::parse(bytes).unwrap();
        let line = layout_line(&font, "Rent, December", BODY);
        assert_eq!(line.glyphs.len(), "Rent, December".len());
        assert!(
            (line.width - expected).abs() <= 0.01,
            "{name} line is {} px wide",
            line.width
        );
    }
}

#[test]
fn kerning_pulls_v_toward_a() {
    let font = font();
    let (a, v) = (font.glyph('A'), font.glyph('V'));
    let scale = BODY / f32::from(font.units_per_em());
    let line = layout_line(&font, "AV", BODY);
    let expected = (font.advance(a) + font.kerning(a, v)) * scale;
    assert!((line.glyphs[1].x - expected).abs() < 1e-4);
    assert!(line.glyphs[1].x < font.advance(a) * scale);
    assert!((line.width - expected - font.advance(v) * scale).abs() < 1e-4);
}

#[test]
fn each_glyph_names_its_character() {
    let line = layout_line(&font(), "a₿c", BODY);
    let indices: Vec<usize> = line.glyphs.iter().map(|glyph| glyph.index).collect();
    assert_eq!(indices, [0, 1, 4]);
}

#[test]
fn a_combining_mark_centres_over_its_base_and_stays_at_zero_when_leading() {
    for (name, bytes) in [("Regular", REGULAR), ("SemiBold", SEMIBOLD)] {
        let font = Font::parse(bytes).unwrap();
        let em = f32::from(font.units_per_em());
        let mut cache = GlyphCache::new();
        let line = layout_line(&font, "e\u{301}x", em);
        let [base, mark, next] = [line.glyphs[0], line.glyphs[1], line.glyphs[2]];
        let drawn = cache.glyph(&font, mark.id, em);
        let ink_left = mark.x + drawn.left as f32;
        let ink_right = ink_left + drawn.mask.width as f32;
        let ink_centre = ink_left + drawn.mask.width as f32 / 2.0;
        let base_advance = font.advance(base.id);
        let base_centre = base.x + base_advance / 2.0;
        assert!(
            (ink_centre - base_centre).abs() <= 1.0,
            "{name} mark ink centre {ink_centre} vs base centre {base_centre}"
        );
        assert!(font.kerning(base.id, next.id) < 0.0, "{name}");
        assert_eq!(next.x, base_advance, "{name}");
        assert!(ink_right < next.x, "{name} mark ink ends at {ink_right}");
        let leading = layout_line(&font, "\u{301}x", em);
        assert_eq!(leading.glyphs[0].x, 0.0, "{name}");
        assert_eq!(leading.glyphs[1].x, 0.0, "{name}");
    }
}

#[test]
fn a_mark_centres_on_a_later_glyph_at_body_size() {
    for (name, bytes) in [("Regular", REGULAR), ("SemiBold", SEMIBOLD)] {
        let font = Font::parse(bytes).unwrap();
        let scale = BODY / f32::from(font.units_per_em());
        let mut cache = GlyphCache::new();
        let line = layout_line(&font, "ae\u{301}x", BODY);
        let [e, mark] = [line.glyphs[1], line.glyphs[2]];
        let drawn = cache.glyph(&font, mark.id, BODY);
        let ink_centre = mark.x + drawn.left as f32 + drawn.mask.width as f32 / 2.0;
        let e_centre = e.x + font.advance(e.id) * scale / 2.0;
        assert!(
            (ink_centre - e_centre).abs() <= HALF_PIXEL,
            "{name} mark ink centre {ink_centre} vs e centre {e_centre}"
        );
    }
}

#[test]
fn a_mark_skips_pair_kerning_over_a_comma() {
    for (name, bytes) in [("Regular", REGULAR), ("SemiBold", SEMIBOLD)] {
        let font = Font::parse(bytes).unwrap();
        let em = f32::from(font.units_per_em());
        let mut cache = GlyphCache::new();
        let line = layout_line(&font, ",\u{300}x", em);
        let [comma, grave, next] = [line.glyphs[0], line.glyphs[1], line.glyphs[2]];
        assert_eq!(font.kerning(comma.id, grave.id), -279.0, "{name}");
        let drawn = cache.glyph(&font, grave.id, em);
        let grave_centre = grave.x + drawn.left as f32 + drawn.mask.width as f32 / 2.0;
        let comma_advance = font.advance(comma.id);
        assert!((grave_centre - comma_advance / 2.0).abs() <= 1.0, "{name}");
        assert_eq!(next.x, comma_advance, "{name}");
    }
}

#[test]
fn an_inkless_zero_advance_glyph_stays_at_the_pen() {
    for bytes in [REGULAR, SEMIBOLD] {
        let font = Font::parse(bytes).unwrap();
        let em = f32::from(font.units_per_em());
        let line = layout_line(&font, "e\u{200B}x", em);
        let e_advance = font.advance(font.glyph('e'));
        assert_eq!(font.advance(line.glyphs[1].id), 0.0);
        assert_eq!(line.glyphs[1].x, e_advance);
        assert_eq!(line.glyphs[2].x, e_advance);
    }
}

#[test]
fn ellipsize_cuts_a_long_string_to_fit() {
    let font = font();
    let long = "Household savings, ".repeat(600)[..10_000].to_string();
    let max = 200.0;
    let shown = ellipsize(&font, &long, BODY, max);
    assert!(shown.ends_with(ELLIPSIS), "{shown}");
    assert!(width(&font, &shown) <= max);
    assert!(shown.chars().count() > 10, "{shown}");
    assert!(
        !shown.contains(" …"),
        "the space before the ellipsis stays: {shown}"
    );
}

#[test]
fn ellipsize_leaves_text_that_fits() {
    let font = font();
    assert_eq!(ellipsize(&font, "Rent", BODY, 100.0), "Rent");
    assert_eq!(ellipsize(&font, "", BODY, 100.0), "");
}

#[test]
fn ellipsize_gives_nothing_when_even_the_ellipsis_is_too_wide() {
    let font = font();
    assert_eq!(ellipsize(&font, "Rent", BODY, 1.0), "");
    assert_eq!(ellipsize(&font, "Rent", BODY, f32::NAN), "");
}

#[test]
fn a_hostile_label_shows_on_one_safe_line() {
    let font = font();
    let label = "\u{202E}evil\nline".repeat(1_000);
    assert_eq!(label.chars().count(), 10_000);
    let max = 240.0;
    let shown = ellipsize(&font, &display_safe(&label, 255), BODY, max);
    assert!(shown.ends_with(ELLIPSIS), "{shown}");
    assert!(!shown.contains(['\n', '\u{202E}']), "{shown}");
    assert!(width(&font, &shown) <= max);
}

#[test]
fn wrap_breaks_at_spaces() {
    let font = font();
    let text = "Pi Office was asked over Nostr and is waiting for its owner to confirm";
    let max = 120.0;
    let lines = wrap(&font, text, BODY, max);
    assert!(lines.len() > 2, "{lines:?}");
    for line in &lines {
        assert!(width(&font, line) <= max, "{line} is too wide");
        assert!(!line.starts_with(' ') && !line.ends_with(' '), "{line:?}");
    }
    assert_eq!(lines.join(" "), text);
}

#[test]
fn wrap_splits_a_word_wider_than_the_line() {
    let font = font();
    let address = "bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq";
    let max = 80.0;
    let lines = wrap(&font, address, BODY, max);
    assert!(lines.len() > 1, "{lines:?}");
    assert!(lines.iter().all(|line| width(&font, line) <= max));
    assert_eq!(lines.concat(), address);
}

#[test]
fn wrap_keeps_line_breaks() {
    let font = font();
    assert_eq!(wrap(&font, "One\n\nTwo", BODY, 500.0), ["One", "", "Two"]);
}

#[test]
fn wrap_never_starts_a_line_with_a_combining_mark() {
    for bytes in [REGULAR, SEMIBOLD] {
        let font = Font::parse(bytes).unwrap();
        let em = f32::from(font.units_per_em());
        let safe = display_safe("i \u{301}i", 16);
        let lines = wrap(&font, &safe, em, 600.0);
        for line in &lines {
            let first = line.chars().next().expect("each wrapped line holds text");
            assert_ne!(first, '\u{301}', "{lines:?}");
            assert!(font.advance(font.glyph(first)) > 0.0, "{lines:?}");
        }
        let w_width = font.advance(font.glyph('W'));
        assert_eq!(wrap(&font, "W\u{301}", em, w_width / 2.0), ["W\u{301}"]);
    }
}

#[test]
fn extreme_and_invalid_sizes_keep_positions_and_widths_finite() {
    for (name, bytes) in [("Regular", REGULAR), ("SemiBold", SEMIBOLD)] {
        let font = Font::parse(bytes).unwrap();
        for px in [f32::MAX, f32::INFINITY, f32::NAN, -BODY] {
            let line = layout_line(&font, "WWWWW", px);
            assert!(
                line.width.is_finite(),
                "{name} width at {px} is {}",
                line.width
            );
            assert!(
                line.glyphs.iter().all(|glyph| glyph.x.is_finite()),
                "{name} glyphs at {px}: {:?}",
                line.glyphs
            );
            let _ = ellipsize(&font, "WWWWW", px, 100.0);
            let _ = wrap(&font, "WWWWW", px, 100.0);
        }
    }
}
