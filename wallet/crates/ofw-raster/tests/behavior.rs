//! These tests check clearing through a clip and the limits of rounded corner radii.

#![forbid(unsafe_code)]

use ofw_raster::{fill_rect, fill_rounded_rect, Canvas, Color, Rect};

const WHITE: Color = Color::hex(0xFFFFFF);

#[test]
fn clear_ignores_the_clip_and_preserves_the_clip_stack() {
    let mut canvas = Canvas::new(3, 1).unwrap();
    canvas.push_clip(Rect::new(1.0, 0.0, 1.0, 1.0));
    canvas.clear(WHITE);
    assert_eq!(canvas.pixels(), &[u32::MAX; 3]);
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 3.0, 1.0), Color::hex(0));
    assert_eq!(canvas.pixels(), &[u32::MAX, 0xFF00_0000, u32::MAX]);
    canvas.pop_clip();
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 3.0, 1.0), Color::hex(0));
    assert_eq!(canvas.pixels(), &[0xFF00_0000; 3]);
}

#[test]
fn a_non_positive_radius_fills_the_rectangle() {
    let rect = Rect::new(0.5, 0.5, 5.0, 3.0);
    let mut expected = Canvas::new(6, 4).unwrap();
    fill_rect(&mut expected, rect, WHITE);
    for radius in [0.0, -1.0, -f32::MAX] {
        let mut canvas = Canvas::new(6, 4).unwrap();
        fill_rounded_rect(&mut canvas, rect, radius, WHITE);
        assert_eq!(canvas.pixels(), expected.pixels());
    }
}

#[test]
fn a_large_radius_shrinks_to_half_the_shorter_side() {
    for rect in [Rect::new(0.0, 0.0, 8.0, 4.0), Rect::new(0.0, 0.0, 4.0, 8.0)] {
        let mut expected = Canvas::new(8, 8).unwrap();
        fill_rounded_rect(&mut expected, rect, 2.0, WHITE);
        for radius in [3.0, f32::MAX] {
            let mut canvas = Canvas::new(8, 8).unwrap();
            fill_rounded_rect(&mut canvas, rect, radius, WHITE);
            assert_eq!(canvas.pixels(), expected.pixels());
        }
    }
}
