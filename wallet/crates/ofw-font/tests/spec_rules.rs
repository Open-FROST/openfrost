//! These tests distinguish supported table and contour rules from nearby invalid cases.

mod common;

use common::review::*;
use common::*;
use ofw_font::{wrap, Font, GlyphId, Path};

#[test]
fn the_last_kern_subtable_can_overflow_its_length() {
    let count = 10_921u16;
    let length = (14 + 6 * u32::from(count)) as u16;
    let mut kern = words(&[0, 1, 0, length, 1, count, 49_152, 13, 16_374]);
    for right in 0..count {
        kern.extend(words(&[1, right, neg(-25)]));
    }
    let bytes = build(unicode_12(), vec![(b"kern", kern)]);
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.kerning(SQUARE, SECOND), -25.0);
    assert_eq!(font.kerning(SQUARE, GlyphId(count - 1)), -25.0);
}

#[test]
fn kern_rejects_minimum_vertical_and_nonzero_formats() {
    for coverage in [0x0003, 0x0000, 0x0201, 0x0101, 0x8001, 0x0005] {
        let kern = one_kern_pair(coverage, 1, 2, -50);
        let bytes = build(unicode_12(), vec![(b"kern", kern)]);
        let font = Font::parse(&bytes).unwrap();
        assert_eq!(font.kerning(SQUARE, SECOND), 0.0, "{coverage:#x}");
    }
}

#[test]
fn format_4_preserves_zero_array_entries_before_delta() {
    let mut format = format_4([0, 1]);
    format[24..26].copy_from_slice(&words(&[1]));
    let bytes = build(cmap(&[(3, 1, format)]), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    assert_eq!(font.glyph('A'), GlyphId::NOTDEF);
    assert_eq!(font.glyph('B'), SECOND);
}

#[test]
fn format_4_adds_delta_to_nonzero_array_entries_with_wrapping() {
    for (entry, delta) in [(1, 1), (0xFFFF, 3)] {
        let mut format = format_4([entry, entry]);
        format[24..26].copy_from_slice(&words(&[delta]));
        let bytes = build(cmap(&[(3, 1, format)]), Vec::new());
        let font = Font::parse(&bytes).unwrap();
        assert_eq!(font.glyph('A'), SECOND);
    }
}

#[test]
fn an_off_curve_start_uses_the_last_on_curve_point() {
    let mut glyph = words(&[1, 0, 0, 500, 500, 2, 0]);
    glyph.extend([0, 1, 1]);
    glyph.extend(words(&[250, 250, neg(-500), 500, neg(-500), 0]));
    let bytes = replace_glyph(SQUARE, glyph);
    let font = Font::parse(&bytes).unwrap();
    let mut expected = Path::new();
    expected.move_to(0.0, 0.0);
    expected.quad_to(250.0, -500.0, 500.0, 0.0);
    expected.line_to(0.0, 0.0);
    expected.close();
    assert_eq!(font.outline(SQUARE), expected);
}

#[test]
fn wrap_preserves_empty_paragraphs() {
    let bytes = build(unicode_12(), Vec::new());
    let font = Font::parse(&bytes).unwrap();
    for (text, expected) in [
        ("", vec![""]),
        ("   ", vec![""]),
        ("A\n", vec!["A", ""]),
        ("A\n\nB", vec!["A", "", "B"]),
    ] {
        assert_eq!(wrap(&font, text, 1000.0, 1000.0), expected);
    }
}
