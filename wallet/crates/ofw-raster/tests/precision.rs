//! These tests keep rectangle edges, clips and path bounds accurate at rounding boundaries.

#![forbid(unsafe_code)]

use ofw_raster::{fill_rect, stroke_rect, Canvas, Color, Path, Rect, MAX_SIDE};

const WHITE: Color = Color::hex(0xFFFFFF);

#[test]
fn a_single_pixel_near_the_side_limit_is_filled() {
    let edge = MAX_SIDE - 8;
    for vertical in [false, true] {
        let (w, h, x, y) = if vertical {
            (1, edge + 2, 0, edge)
        } else {
            (edge + 2, 1, edge, 0)
        };
        let mut canvas = Canvas::new(w, h).unwrap();
        fill_rect(&mut canvas, Rect::new(x as f32, y as f32, 1.0, 1.0), WHITE);
        assert_eq!(canvas.pixel(x, y), u32::MAX);
        assert_eq!(canvas.pixel(w - 1, h - 1), 0);
    }
}

#[test]
fn a_scrolled_border_keeps_its_visible_edge() {
    for vertical in [false, true] {
        let rect = if vertical {
            Rect::new(0.0, -100_000_000.0, 10.0, 100_000_008.0)
        } else {
            Rect::new(-100_000_000.0, 0.0, 100_000_008.0, 10.0)
        };
        let mut canvas = Canvas::new(12, 12).unwrap();
        stroke_rect(&mut canvas, rect, 1.0, WHITE);
        for y in 0..12 {
            for x in 0..12 {
                let (x, y) = if vertical { (y, x) } else { (x, y) };
                let border = x < 8 && y < 10 && (x == 7 || y == 0 || y == 9);
                let (cx, cy) = if vertical { (y, x) } else { (x, y) };
                assert_eq!(canvas.pixel(cx, cy), if border { u32::MAX } else { 0 });
            }
        }
    }
}

#[test]
fn a_border_near_the_side_limit_keeps_both_sides() {
    let edge = MAX_SIDE - 8;
    let mut canvas = Canvas::new(edge + 5, 3).unwrap();
    stroke_rect(
        &mut canvas,
        Rect::new(edge as f32, 0.0, 4.0, 3.0),
        1.0,
        WHITE,
    );
    for x in 0..5 {
        assert_eq!(
            canvas.pixel(edge + x, 1),
            if x == 0 || x == 3 { u32::MAX } else { 0 }
        );
    }
}

#[test]
fn a_clip_below_half_a_pixel_rounds_down() {
    let mut canvas = Canvas::new(3, 3).unwrap();
    let below_half = f32::from_bits(0x3EFF_FFFF);
    canvas.push_clip(Rect::new(below_half, below_half, 1.0, 1.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 3.0, 3.0), WHITE);
    assert_eq!(canvas.pixels(), &[u32::MAX, 0, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn an_odd_integer_clip_edge_stays_at_its_pixel() {
    let edge = MAX_SIDE - 7;
    let mut canvas = Canvas::new(edge + 3, 1).unwrap();
    canvas.push_clip(Rect::new(edge as f32, 0.0, 2.0, 1.0));
    fill_rect(
        &mut canvas,
        Rect::new((edge - 1) as f32, 0.0, 4.0, 1.0),
        WHITE,
    );
    assert_eq!(
        &canvas.pixels()[edge as usize - 1..],
        &[0, u32::MAX, u32::MAX, 0]
    );
}

#[test]
fn a_clip_near_the_side_limit_keeps_a_single_pixel() {
    let edge = MAX_SIDE - 8;
    let mut canvas = Canvas::new(edge + 2, 1).unwrap();
    canvas.push_clip(Rect::new(edge as f32, 0.0, 1.0, 1.0));
    fill_rect(&mut canvas, Rect::new(edge as f32, 0.0, 2.0, 1.0), WHITE);
    assert_eq!(&canvas.pixels()[edge as usize..], &[u32::MAX, 0]);
}

#[test]
fn a_non_drawable_clip_blocks_drawing_until_popped() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
        for vertical in [false, true] {
            let rect = if vertical {
                Rect::new(0.0, 0.0, 3.0, bad)
            } else {
                Rect::new(0.0, 0.0, bad, 3.0)
            };
            let mut canvas = Canvas::new(3, 3).unwrap();
            let full = Rect::new(0.0, 0.0, 3.0, 3.0);
            canvas.push_clip(Rect::new(1.0, 1.0, 1.0, 1.0));
            canvas.push_clip(rect);
            canvas.push_clip(full);
            fill_rect(&mut canvas, full, WHITE);
            assert_eq!(canvas.pixels(), &[0; 9], "clip {rect:?}");
            canvas.pop_clip();
            canvas.pop_clip();
            fill_rect(&mut canvas, full, WHITE);
            assert_eq!(canvas.pixels(), &[0, 0, 0, 0, u32::MAX, 0, 0, 0, 0]);
        }
    }
}

#[test]
fn path_bounds_round_outward() {
    let mut path = Path::new();
    path.move_to(-1e8, -1e8).line_to(1.0, 1.0);
    let rect = path.bounds().unwrap();
    assert_eq!((rect.x, rect.y), (-1e8, -1e8));
    assert!(f64::from(rect.x) + f64::from(rect.w) >= 1.0);
    assert!(f64::from(rect.y) + f64::from(rect.h) >= 1.0);
}

#[test]
fn path_bounds_refuse_extents_that_cannot_fit_a_finite_rect() {
    for vertical in [false, true] {
        let mut path = Path::new();
        if vertical {
            path.move_to(-1.0, -f32::MAX).line_to(1.0, f32::MAX);
        } else {
            path.move_to(-f32::MAX, -1.0).line_to(f32::MAX, 1.0);
        }
        assert_eq!(path.bounds(), None);
    }
}

#[test]
fn path_bounds_preserve_a_small_extension_beyond_a_large_span() {
    for (low, high) in [(-f32::MIN_POSITIVE, 1e30), (-1e30, f32::MIN_POSITIVE)] {
        let mut path = Path::new();
        path.move_to(low, 0.0).line_to(high, 1.0);
        assert_eq!(path.bounds().unwrap().w, 1e30_f32.next_up());
    }
    let mut path = Path::new();
    path.move_to(-f32::MIN_POSITIVE, 0.0).line_to(f32::MAX, 1.0);
    assert_eq!(path.bounds(), None);
}
