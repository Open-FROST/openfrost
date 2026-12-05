//! These tests draw rectangles, clips and masks into small canvases and check the pixels.

#![forbid(unsafe_code)]

mod common;

use common::{assert_alpha, assert_navy_where, covered, NAVY, OPAQUE_NAVY};
use ofw_raster::{
    draw_mask, fill_path, fill_rect, fill_rounded_rect, stroke_rect, Canvas, Color, Mask, Path,
    Rect, MAX_SIDE,
};

fn gray(level: u8, a: u8) -> Color {
    Color {
        r: level,
        g: level,
        b: level,
        a,
    }
}

#[test]
fn fill_rect_with_integer_bounds_sets_exact_pixels() {
    let mut canvas = Canvas::new(8, 8).unwrap();
    fill_rect(&mut canvas, Rect::new(2.0, 3.0, 4.0, 2.0), NAVY);
    assert_navy_where(&canvas, |x, y| (2..6).contains(&x) && (3..5).contains(&y));
}

#[test]
fn a_half_pixel_edge_gives_half_alpha() {
    let mut canvas = Canvas::new(3, 1).unwrap();
    fill_rect(&mut canvas, Rect::new(0.5, 0.0, 2.0, 1.0), NAVY);
    assert_alpha(&canvas, 0, 0, 128);
    assert_eq!(canvas.pixel(1, 0), OPAQUE_NAVY);
    assert_alpha(&canvas, 2, 0, 128);
}

#[test]
fn a_rounded_rect_leaves_its_corners_transparent() {
    let mut canvas = Canvas::new(20, 20).unwrap();
    fill_rounded_rect(&mut canvas, Rect::new(0.0, 0.0, 20.0, 20.0), 4.0, NAVY);
    for (x, y) in [(0, 0), (19, 0), (0, 19), (19, 19)] {
        assert_eq!(canvas.pixel(x, y), 0, "corner ({x}, {y})");
    }
    for (x, y) in [(4, 0), (15, 0), (0, 4), (10, 10), (19, 15)] {
        assert_eq!(canvas.pixel(x, y), OPAQUE_NAVY, "pixel ({x}, {y})");
    }
    let area = 400.0 - (4.0 - std::f32::consts::PI) * 16.0;
    let drawn = covered(&canvas);
    assert!(
        (drawn - area).abs() <= area * 0.01,
        "covered {drawn} of {area}"
    );
}

#[test]
fn a_clip_stops_drawing_outside_it() {
    let mut canvas = Canvas::new(8, 8).unwrap();
    canvas.push_clip(Rect::new(2.0, 2.0, 3.0, 3.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 8.0, 8.0), NAVY);
    canvas.pop_clip();
    assert_navy_where(&canvas, |x, y| (2..5).contains(&x) && (2..5).contains(&y));
    fill_rect(&mut canvas, Rect::new(7.0, 7.0, 1.0, 1.0), NAVY);
    assert_eq!(
        canvas.pixel(7, 7),
        OPAQUE_NAVY,
        "the clip outlived pop_clip"
    );
}

#[test]
fn nested_clips_intersect_for_every_kind_of_drawing() {
    let full = Rect::new(0.0, 0.0, 8.0, 8.0);
    let mut square = Path::new();
    square.move_to(0.0, 0.0).line_to(8.0, 0.0).line_to(8.0, 8.0);
    square.line_to(0.0, 8.0);
    let mask = Mask {
        width: 8,
        height: 8,
        alpha: vec![255; 64],
    };
    let draws: [&dyn Fn(&mut Canvas); 4] = [
        &|c| fill_path(c, &square, NAVY),
        &|c| draw_mask(c, &mask, 0, 0, NAVY),
        &|c| stroke_rect(c, full, 4.0, NAVY),
        &|c| fill_rounded_rect(c, full, 0.5, NAVY),
    ];
    for draw in draws {
        let mut canvas = Canvas::new(8, 8).unwrap();
        canvas.push_clip(Rect::new(1.0, 1.0, 4.0, 6.0));
        canvas.push_clip(Rect::new(3.0, 0.0, 5.0, 5.0));
        draw(&mut canvas);
        assert_navy_where(&canvas, |x, y| (3..5).contains(&x) && (1..5).contains(&y));
    }
}

#[test]
fn a_fractional_clip_snaps_to_whole_pixels() {
    let mut canvas = Canvas::new(6, 1).unwrap();
    canvas.push_clip(Rect::new(1.4, 0.0, 2.2, 1.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 6.0, 1.0), NAVY);
    assert_navy_where(&canvas, |x, _| (1..4).contains(&x));
}

#[test]
fn an_inverted_clip_draws_nothing() {
    let mut canvas = Canvas::new(4, 4).unwrap();
    canvas.push_clip(Rect::new(2.0, 0.0, -1.0, 4.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 4.0, 4.0), NAVY);
    canvas.push_clip(Rect::new(0.0, 0.0, 4.0, 4.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 4.0, 4.0), NAVY);
    assert!(canvas.pixels().iter().all(|&pixel| pixel == 0));
}

#[test]
fn source_over_blends_in_premultiplied_space() {
    let mut canvas = Canvas::new(2, 1).unwrap();
    canvas.clear(Color::hex(0xFFFFFF));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 1.0, 1.0), gray(0, 128));
    assert_eq!(canvas.pixel(0, 0), 0xFF7F_7F7F);
    assert_eq!(canvas.pixel(1, 0), 0xFFFF_FFFF);
    let mut clear = Canvas::new(1, 1).unwrap();
    fill_rect(&mut clear, Rect::new(0.0, 0.0, 1.0, 1.0), gray(0, 128));
    assert_eq!(clear.pixel(0, 0), 0x8000_0000);
}

/// Colour, alpha and coverage round once together, so a faint colour through a partial mask
/// lands on the nearest level. 160 at alpha 4 and coverage 213 over 127 gives 127.43.
#[test]
fn a_blend_rounds_once() {
    let mut canvas = Canvas::new(1, 1).unwrap();
    canvas.clear(gray(127, 255));
    let mask = Mask {
        width: 1,
        height: 1,
        alpha: vec![213],
    };
    draw_mask(&mut canvas, &mask, 0, 0, gray(160, 4));
    assert_eq!(canvas.pixel(0, 0), 0xFF7F_7F7F);
}

#[test]
fn stroke_rect_draws_its_border_inside_the_rect() {
    let mut canvas = Canvas::new(6, 6).unwrap();
    stroke_rect(&mut canvas, Rect::new(1.0, 1.0, 4.0, 4.0), 1.0, NAVY);
    let ring = |v: u32| v == 1 || v == 4;
    assert_navy_where(&canvas, |x, y| {
        (1..5).contains(&x) && (1..5).contains(&y) && (ring(x) || ring(y))
    });
}

/// A border of one point at a scale of 2 is two whole pixels, and stays sharp.
#[test]
fn a_one_point_border_at_twice_the_scale_stays_sharp() {
    let scale = 2.0;
    let mut canvas = Canvas::new(24, 24).unwrap();
    let rect = Rect::new(2.0 * scale, 2.0 * scale, 8.0 * scale, 8.0 * scale);
    stroke_rect(&mut canvas, rect, scale, NAVY);
    let inside = |v: u32| (4..20).contains(&v);
    let ring = |v: u32| (4..6).contains(&v) || (18..20).contains(&v);
    assert_navy_where(&canvas, |x, y| {
        inside(x) && inside(y) && (ring(x) || ring(y))
    });
}

#[test]
fn a_border_too_wide_for_its_rect_fills_the_rect() {
    let mut canvas = Canvas::new(6, 6).unwrap();
    stroke_rect(&mut canvas, Rect::new(1.0, 1.0, 4.0, 4.0), 3.0, NAVY);
    assert_navy_where(&canvas, |x, y| (1..5).contains(&x) && (1..5).contains(&y));
}

#[test]
fn a_fractional_stroke_has_no_seam_at_its_corners() {
    let mut canvas = Canvas::new(7, 7).unwrap();
    stroke_rect(&mut canvas, Rect::new(0.5, 0.5, 6.0, 6.0), 1.0, NAVY);
    assert_alpha(&canvas, 0, 0, 64);
    assert_alpha(&canvas, 3, 0, 128);
    assert_alpha(&canvas, 1, 1, 191);
    assert_alpha(&canvas, 0, 3, 128);
    assert_alpha(&canvas, 1, 3, 128);
    assert_eq!(canvas.pixel(3, 3), 0);
}

#[test]
fn draw_mask_places_the_mask_and_clips_at_the_edges() {
    let mask = Mask {
        width: 2,
        height: 2,
        alpha: vec![255, 128, 0, 255],
    };
    let mut canvas = Canvas::new(4, 4).unwrap();
    draw_mask(&mut canvas, &mask, 1, 1, NAVY);
    assert_eq!(canvas.pixel(1, 1), OPAQUE_NAVY);
    assert_alpha(&canvas, 2, 1, 128);
    assert_eq!(canvas.pixel(1, 2), 0);
    assert_eq!(canvas.pixel(2, 2), OPAQUE_NAVY);
    let mut edge = Canvas::new(4, 4).unwrap();
    draw_mask(&mut edge, &mask, -1, 3, NAVY);
    assert_alpha(&edge, 0, 3, 128);
    assert!((covered(&edge) - 128.0 / 255.0).abs() < 0.01);
}

#[test]
fn a_mask_short_of_rows_draws_the_rows_it_holds() {
    let short = Mask {
        width: 2,
        height: 3,
        alpha: vec![255, 255, 255],
    };
    let mut canvas = Canvas::new(2, 3).unwrap();
    draw_mask(&mut canvas, &short, 0, 0, NAVY);
    assert_navy_where(&canvas, |_, y| y == 0);
    let empty = Mask {
        width: 0,
        height: 3,
        alpha: vec![255; 3],
    };
    let mut canvas = Canvas::new(2, 3).unwrap();
    draw_mask(&mut canvas, &empty, 0, 0, NAVY);
    assert_navy_where(&canvas, |_, _| false);
}

/// Rectangles clipped at the largest supported side still land on the right pixels.
#[test]
fn a_canvas_at_the_side_limit_draws_at_its_right_edge() {
    let width = MAX_SIDE;
    let mut canvas = Canvas::new(width, 1).unwrap();
    fill_rect(
        &mut canvas,
        Rect::new((width - 1) as f32, 0.0, 2.0, 1.0),
        NAVY,
    );
    assert_eq!(canvas.pixel(width - 1, 0), OPAQUE_NAVY);
}

/// An empty clip stops a fill before it walks any rows, however tall.
#[test]
fn an_empty_area_draws_without_walking_its_rows() {
    let mut canvas = Canvas::new(2, 2).unwrap();
    canvas.push_clip(Rect::new(0.0, 0.0, 0.0, 2.0));
    fill_rect(&mut canvas, Rect::new(0.0, 0.0, 1.0, 4e9), NAVY);
    stroke_rect(&mut canvas, Rect::new(0.0, 0.0, 1.0, 4e9), 1.0, NAVY);
    let mut tall = Path::new();
    tall.move_to(0.0, 0.0).line_to(0.0, 4e9).line_to(1.0, 4e9);
    fill_path(&mut canvas, &tall, NAVY);
    assert_eq!(canvas.pixels(), &[0; 4]);
}

#[test]
fn hostile_sizes_draw_nothing() {
    let mut canvas = Canvas::new(4, 4).unwrap();
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let square = Rect::new(0.0, 0.0, 4.0, 4.0);
    fill_rect(&mut canvas, Rect::new(nan, 0.0, 2.0, 2.0), NAVY);
    fill_rect(&mut canvas, Rect::new(-inf, -inf, inf, inf), NAVY);
    fill_rect(&mut canvas, Rect::new(1.0, 1.0, -2.0, 2.0), NAVY);
    for width in [nan, inf, -inf, 0.0, -1.0] {
        stroke_rect(&mut canvas, square, width, NAVY);
    }
    for radius in [nan, inf, -inf] {
        fill_rounded_rect(&mut canvas, square, radius, NAVY);
    }
    fill_rounded_rect(&mut canvas, Rect::new(0.0, 0.0, nan, 4.0), 2.0, NAVY);
    canvas.push_clip(Rect::new(nan, nan, 2.0, 2.0));
    fill_rect(&mut canvas, square, NAVY);
    canvas.pop_clip();
    assert!(canvas.pixels().iter().all(|&pixel| pixel == 0));
}

#[test]
#[should_panic(expected = "#RRGGBB")]
fn hex_refuses_a_colour_with_alpha() {
    let _ = Color::hex(0x8010_2F3B);
}

#[test]
#[should_panic(expected = "off the canvas")]
fn pixel_refuses_a_point_off_the_canvas() {
    let _ = Canvas::new(2, 2).unwrap().pixel(2, 0);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "pop_clip without a push_clip")]
fn pop_clip_without_push_clip_panics_in_debug_builds() {
    Canvas::new(2, 2).unwrap().pop_clip();
}
