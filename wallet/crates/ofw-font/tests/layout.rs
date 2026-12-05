//! These tests lay out text in the bundled Regular face, on one line and wrapped, and cut a
//! hostile label down to one safe line.

use ofw_font::{display_safe, ellipsize, layout_line, wrap, Font, REGULAR};

const BODY: f32 = 13.0;
/// This is the width of "Rent, December" at 13 px, recorded once from this layout, and the test
/// allows 0.01 px either way, so a lost kerning pair fails the test. CoreText
/// gives the same width for the same face, size and text, kerning included.
const RENT_DECEMBER: f32 = 94.068;
const ELLIPSIS: char = '…';

fn font() -> Font<'static> {
    Font::parse(REGULAR).expect("the Regular face parses")
}

fn width(font: &Font, text: &str) -> f32 {
    layout_line(font, text, BODY).width
}

#[test]
fn rent_december_keeps_its_recorded_width() {
    let line = layout_line(&font(), "Rent, December", BODY);
    assert_eq!(line.glyphs.len(), "Rent, December".len());
    assert!(
        (line.width - RENT_DECEMBER).abs() <= 0.01,
        "the line is {} px wide",
        line.width
    );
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
