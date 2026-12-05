//! These tests cover rejected allocations and rounding at the limits of coordinate precision.

#![forbid(unsafe_code)]

use ofw_raster::{fill_rect, fill_rounded_rect, Canvas, Color, Mask, Path, Rect, MAX_SIDE};

const WHITE: Color = Color::hex(0xFFFFFF);

#[test]
fn canvas_rejects_invalid_dimensions() {
    for (width, height) in invalid_dimensions() {
        let canvas = Canvas::new(width, height);
        assert!(canvas.is_none(), "accepted {width} by {height}");
    }
}

#[test]
fn mask_rejects_invalid_dimensions_even_for_an_empty_path() {
    let mut square = Path::new();
    square.move_to(0.0, 0.0).line_to(1.0, 0.0).line_to(1.0, 1.0);
    for (width, height) in invalid_dimensions() {
        for path in [&Path::new(), &square] {
            let mask = Mask::from_path(path, width, height);
            assert!(mask.is_none(), "accepted {width} by {height}");
        }
    }
}

#[test]
fn the_side_limit_is_inclusive_for_both_allocators() {
    for (width, height) in [(1, 1), (MAX_SIDE, 1), (1, MAX_SIDE)] {
        let canvas = Canvas::new(width, height).unwrap();
        assert_eq!((canvas.width(), canvas.height()), (width, height));
        assert_eq!(canvas.pixels(), vec![0; (width * height) as usize]);
        let mask = Mask::from_path(&Path::new(), width, height).unwrap();
        assert_eq!((mask.width, mask.height), (width, height));
        assert_eq!(mask.alpha, vec![0; (width * height) as usize]);
    }
}

fn invalid_dimensions() -> [(u32, u32); 10] {
    [
        (u32::MAX, u32::MAX),
        (1_000_000, 1_000_000),
        (0, 1),
        (1, 0),
        (0, 0),
        (16_385, 1),
        (1, 16_385),
        (8_193, 8_192),
        (8_192, 8_193),
        (16_384, 16_384),
    ]
}

#[test]
fn a_clip_edge_just_below_half_does_not_round_twice() {
    for vertical in [false, true] {
        let mut canvas = Canvas::new(1, 1).unwrap();
        let below_zero = -2.0_f32.powi(-54);
        let clip = if vertical {
            Rect::new(0.0, below_zero, 1.0, 0.5)
        } else {
            Rect::new(below_zero, 0.0, 0.5, 1.0)
        };
        canvas.push_clip(clip);
        fill_rect(&mut canvas, Rect::new(0.0, 0.0, 1.0, 1.0), WHITE);
        assert_eq!(canvas.pixel(0, 0), 0);
    }
}

#[test]
fn a_clip_edge_with_an_offset_lost_in_f64_rounds_the_exact_sum() {
    for vertical in [false, true] {
        for (offset, expected) in [
            (-2.0_f32.powi(-55), 0),
            (0.0, u32::MAX),
            (2.0_f32.powi(-55), u32::MAX),
        ] {
            let mut canvas = Canvas::new(1, 1).unwrap();
            let clip = if vertical {
                Rect::new(0.0, offset, 1.0, 0.5)
            } else {
                Rect::new(offset, 0.0, 0.5, 1.0)
            };
            canvas.push_clip(clip);
            fill_rect(&mut canvas, Rect::new(0.0, 0.0, 1.0, 1.0), WHITE);
            assert_eq!(canvas.pixel(0, 0), expected);
        }
    }
}

#[test]
fn clips_with_a_shared_edge_cover_each_pixel_once() {
    let color = Color { a: 128, ..WHITE };
    for edge in [0.5_f32.next_down(), 0.5, 0.5_f32.next_up(), 1.5] {
        for vertical in [false, true] {
            let mut canvas = Canvas::new(3, 3).unwrap();
            for (start, length) in [(0.0, edge), (edge, 3.0)] {
                let clip = if vertical {
                    Rect::new(0.0, start, 3.0, length)
                } else {
                    Rect::new(start, 0.0, length, 3.0)
                };
                canvas.push_clip(clip);
                fill_rect(&mut canvas, Rect::new(0.0, 0.0, 3.0, 3.0), color);
                canvas.pop_clip();
            }
            assert_eq!(canvas.pixels(), &[0x8080_8080; 9]);
        }
    }
}

#[test]
fn the_canvas_from_the_far_rounded_pixel_case_is_rejected() {
    assert!(Canvas::new(16_777_218, 1).is_none());
    assert!(Canvas::new(1, 16_777_218).is_none());
}

#[test]
fn a_far_scrolled_rounded_rectangle_keeps_its_visible_corners() {
    for vertical in [false, true] {
        let orient = |r: Rect| {
            if vertical {
                Rect::new(r.y, r.x, r.h, r.w)
            } else {
                r
            }
        };
        for radius in [0.5, 2.0, 4.0] {
            let mut expected = Canvas::new(12, 12).unwrap();
            let mut actual = Canvas::new(12, 12).unwrap();
            let clip = orient(Rect::new(2.0, 1.0, 8.0, 10.0));
            expected.push_clip(clip);
            actual.push_clip(clip);
            fill_rounded_rect(
                &mut expected,
                orient(Rect::new(-8.0, 0.5, 16.0, 10.0)),
                radius,
                WHITE,
            );
            fill_rounded_rect(
                &mut actual,
                orient(Rect::new(-1e8, 0.5, 100_000_008.0, 10.0)),
                radius,
                WHITE,
            );
            assert_eq!(actual.pixels(), expected.pixels());
            assert_eq!(actual.pixel(4, 4), u32::MAX);
        }
    }
}
