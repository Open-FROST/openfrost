//! This module fills rectangles, rounded rectangles and paths, and draws colours through coverage
//! masks, into any [`Target`].

use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};

use crate::canvas::{Color, Rect};
use crate::clip::Bounds;
use crate::coverage::{to_alpha, Coverage, Mask};
use crate::path::{Path, Vertex};
use crate::target::{Spot, Target};

/// This is tan(22.5°), which places the control point of a 45° arc drawn as one quadratic curve.
const TAN_PI_8: f64 = SQRT_2 - 1.0;

#[cfg(test)]
std::thread_local! {
    /// This counts rows entered by `fill_frame` on the current thread so unit tests see whether an
    /// empty area returns before the row loop.
    static FRAME_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `fill_rect` fills `rect`, with the edge pixels covered in part blended in part.
/// Its edges are computed in `f64` before clipping or measuring coverage.
pub fn fill_rect(target: &mut impl Target, rect: Rect, color: Color) {
    fill_frame(target, rect, f64::INFINITY, color);
}

/// `stroke_rect` draws a border `width` pixels wide inside `rect`, like a CSS border.
///
/// The border lies inside the rectangle, so a rectangle on whole pixels with a border of whole
/// pixels stays sharp. A border too wide for the rectangle fills the rectangle.
/// Both the outer edges and their insets are computed in `f64`.
pub fn stroke_rect(target: &mut impl Target, rect: Rect, width: f32, color: Color) {
    if !width.is_finite() || width <= 0.0 {
        return;
    }
    fill_frame(target, rect, width.into(), color);
}

/// `fill_rounded_rect` fills `rect` with each corner rounded to a quarter circle of `radius`.
/// A radius larger than [`crate::MAX_SIDE`] pixels draws as [`crate::MAX_SIDE`].
/// The radius shrinks to half the shorter side where it would not fit.
/// Edges are computed in `f64` and cut to the current clip widened by the radius plus one
/// pixel before the outline is stored in `f32`, preserving visible edges of scrolled rectangles.
pub fn fill_rounded_rect(target: &mut impl Target, rect: Rect, radius: f32, color: Color) {
    if !radius.is_finite() || !rect.is_drawable() || color.a == 0 {
        return;
    }
    if radius <= 0.0 {
        return fill_rect(target, rect, color);
    }
    let [left, top, right, bottom] = rect.edges();
    let clip = target.clip();
    if clip.around(left, top, right, bottom).is_empty() {
        return;
    }
    // Capping the radius preserves the extra pixel in the margin and keeps moved corners outside
    // the clip.
    let radius = f64::from(radius)
        .min(f64::from(crate::MAX_SIDE))
        .min(f64::from(rect.w) / 2.0)
        .min(f64::from(rect.h) / 2.0);
    fill_path(target, &rounded(rect.edges(), radius, clip), color);
}

/// `fill_path` fills `path` by the non-zero rule as the crate docs describe, with anti-aliased
/// edges.
pub fn fill_path(target: &mut impl Target, path: &Path, color: Color) {
    let Some((min, max)) = path.extent() else {
        return;
    };
    let area = target
        .clip()
        .around(min.x.into(), min.y.into(), max.x.into(), max.y.into());
    if area.is_empty() || color.a == 0 {
        return;
    }
    let origin = Vertex {
        x: area.x0.into(),
        y: area.y0.into(),
    };
    let Some(mut coverage) = Coverage::new(area.x1 - area.x0, area.y1 - area.y0) else {
        return;
    };
    path.lines(|a, b| coverage.add_line(a - origin, b - origin));
    coverage.for_each(|x, y, alpha| {
        let at = Spot {
            x: area.x0 + x,
            y: area.y0 + y,
        };
        target.blend(at, color, alpha);
    });
}

/// `draw_mask` blends `color` into the target through `mask`, with the mask's top-left pixel at
/// (`x`, `y`). Rows missing from the mask's `alpha` draw nothing.
/// A transparent colour returns without visiting any pixels.
pub fn draw_mask(target: &mut impl Target, mask: &Mask, x: i32, y: i32, color: Color) {
    if color.a == 0 {
        return;
    }
    let (x, y) = (i64::from(x), i64::from(y));
    let clip = target.clip();
    let width = mask.width as usize;
    let Some(rows) = mask.alpha.len().checked_div(width) else {
        return;
    };
    let height = rows.min(mask.height as usize) as i64;
    let (x0, x1) = (
        x.max(clip.x0.into()),
        (x + width as i64).min(clip.x1.into()),
    );
    let (y0, y1) = (y.max(clip.y0.into()), (y + height).min(clip.y1.into()));
    for cy in y0..y1 {
        let row = &mask.alpha[(cy - y) as usize * width..];
        for cx in x0..x1 {
            let at = Spot {
                x: cx as u32,
                y: cy as u32,
            };
            target.blend(at, color, row[(cx - x) as usize]);
        }
    }
}

/// `fill_frame` fills a border of `width` inside `outer`. An infinite width fills the rectangle.
///
/// Each pixel takes the exact area it shares with the frame, so the corners of a frame on
/// fractional pixels show no seam where the sides meet.
fn fill_frame(target: &mut impl Target, outer: Rect, width: f64, color: Color) {
    if !outer.is_drawable() || color.a == 0 {
        return;
    }
    let [left, top, right, bottom] = outer.edges();
    let area = target.clip().around(left, top, right, bottom);
    if area.is_empty() {
        return;
    }
    for y in area.y0..area.y1 {
        #[cfg(test)]
        FRAME_ROWS.with(|rows| rows.set(rows.get() + 1));
        let (outer_y, inner_y) = (
            overlap(y, top, bottom),
            overlap(y, top + width, bottom - width),
        );
        for x in area.x0..area.x1 {
            let (outer_x, inner_x) = (
                overlap(x, left, right),
                overlap(x, left + width, right - width),
            );
            let shared = outer_x * outer_y - inner_x * inner_y;
            target.blend(Spot { x, y }, color, to_alpha(shared));
        }
    }
}

/// `overlap` gives how much of the pixel at `p` lies between `start` and `end`.
fn overlap(p: u32, start: f64, end: f64) -> f64 {
    let low = f64::from(p);
    let shared = (low + 1.0).min(end) - low.max(start);
    shared.clamp(0.0, 1.0)
}

/// `rounded` gives an outline with corners of radius `r`, clockwise from the clipped top edge.
fn rounded([left, top, right, bottom]: [f64; 4], r: f64, clip: Bounds) -> Path {
    const UP: (f64, f64) = (0.0, -1.0);
    const RIGHT: (f64, f64) = (1.0, 0.0);
    const DOWN: (f64, f64) = (0.0, 1.0);
    const LEFT: (f64, f64) = (-1.0, 0.0);
    let margin = r + 1.0;
    // A moved corner stays beyond the clip, so its rounding cannot change visible pixels.
    let [left, top, right, bottom] = [
        left.max(f64::from(clip.x0) - margin),
        top.max(f64::from(clip.y0) - margin),
        right.min(f64::from(clip.x1) + margin),
        bottom.min(f64::from(clip.y1) + margin),
    ];
    let mut path = Path::new();
    path.move_to((left + r) as f32, top as f32)
        .line_to((right - r) as f32, top as f32);
    corner(&mut path, (right - r, top + r), r, UP, RIGHT);
    path.line_to(right as f32, (bottom - r) as f32);
    corner(&mut path, (right - r, bottom - r), r, RIGHT, DOWN);
    path.line_to((left + r) as f32, bottom as f32);
    corner(&mut path, (left + r, bottom - r), r, DOWN, LEFT);
    path.line_to(left as f32, (top + r) as f32);
    corner(&mut path, (left + r, top + r), r, LEFT, UP);
    path.close();
    path
}

/// `corner` adds a quarter circle around `center` from direction `from` to direction `to`, as two
/// quadratic curves of 45° each. They stray from the circle by at most 0.3% of the radius.
fn corner(path: &mut Path, center: (f64, f64), r: f64, from: (f64, f64), to: (f64, f64)) {
    let at = |a: f64, b: f64| {
        let x = center.0 + a * from.0 + b * to.0;
        (x as f32, (center.1 + a * from.1 + b * to.1) as f32)
    };
    let (reach, half) = (r * TAN_PI_8, r * FRAC_1_SQRT_2);
    let [c1, mid, c2, end] = [at(r, reach), at(half, half), at(reach, r), at(0.0, r)];
    path.quad_to(c1.0, c1.1, mid.0, mid.1);
    path.quad_to(c2.0, c2.1, end.0, end.1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::test_target::Probe;

    #[test]
    fn a_huge_radius_matches_an_unclipped_outline_with_the_capped_radius() {
        let r = 2.0_f32.powi(54);
        let rect = Rect::new(-r, 0.5, 4.0 * r, 2.0 * r);
        let white = Color::hex(0xFFFFFF);
        let mut actual = Canvas::new(4, 1).unwrap();
        actual.push_clip(Rect::new(3.0, 0.0, 1.0, 1.0));
        let mut expected = actual.clone();
        let outline = unclipped_rounded(rect.edges(), f64::from(crate::MAX_SIDE));
        fill_path(&mut expected, &outline, white);
        assert_eq!(expected.pixels(), &[0, 0, 0, 0x8080_8080]);
        fill_rounded_rect(&mut actual, rect, r, white);
        assert_eq!(actual.pixels(), expected.pixels());
    }

    fn unclipped_rounded([left, top, right, bottom]: [f64; 4], r: f64) -> Path {
        let mut path = Path::new();
        path.move_to((left + r) as f32, top as f32)
            .line_to((right - r) as f32, top as f32);
        corner(&mut path, (right - r, top + r), r, (0.0, -1.0), (1.0, 0.0));
        path.line_to(right as f32, (bottom - r) as f32);
        corner(
            &mut path,
            (right - r, bottom - r),
            r,
            (1.0, 0.0),
            (0.0, 1.0),
        );
        path.line_to((left + r) as f32, bottom as f32);
        corner(
            &mut path,
            (left + r, bottom - r),
            r,
            (0.0, 1.0),
            (-1.0, 0.0),
        );
        path.line_to(left as f32, (top + r) as f32);
        corner(&mut path, (left + r, top + r), r, (-1.0, 0.0), (0.0, -1.0));
        path.close();
        path
    }

    #[test]
    fn a_far_scrolled_outline_keeps_its_points_near_the_current_clip() {
        let clip = Bounds {
            x0: 2,
            y0: 1,
            x1: 10,
            y1: 11,
        };
        let path = rounded(Rect::new(-1e8, 0.5, 100_000_008.0, 10.0).edges(), 0.5, clip);
        let (min, max) = path.extent().unwrap();
        assert_eq!((min.x, min.y), (0.5, 0.5));
        assert_eq!((max.x, max.y), (8.0, 10.5));
    }

    #[test]
    fn a_transparent_mask_never_visits_pixels() {
        let mut probe = Probe::new(2, 2);
        let mask = Mask {
            width: 2,
            height: 2,
            alpha: vec![255; 4],
        };
        for color in [
            Color::TRANSPARENT,
            Color {
                r: 255,
                g: 255,
                b: 255,
                a: 0,
            },
        ] {
            draw_mask(&mut probe, &mask, 0, 0, color);
            assert_eq!(probe.visits(), 0);
        }
    }

    #[test]
    fn a_horizontally_empty_frame_area_walks_no_rows() {
        let mut canvas = Canvas::new(8, 16).unwrap();
        let ink = Color::hex(0x102F3B);

        FRAME_ROWS.with(|rows| rows.set(0));
        fill_rect(&mut canvas, Rect::new(0.0, 0.0, 2.0, 4.0), ink);
        assert_eq!(FRAME_ROWS.with(std::cell::Cell::get), 4);

        canvas.push_clip(Rect::new(0.0, 0.0, 2.0, 16.0));
        FRAME_ROWS.with(|rows| rows.set(0));
        fill_rect(&mut canvas, Rect::new(4.0, 0.0, 2.0, 16.0), ink);
        stroke_rect(&mut canvas, Rect::new(4.0, 0.0, 2.0, 16.0), 1.0, ink);
        assert_eq!(FRAME_ROWS.with(std::cell::Cell::get), 0);

        canvas.push_clip(Rect::new(4.0, 0.0, 2.0, 16.0));
        FRAME_ROWS.with(|rows| rows.set(0));
        fill_rect(&mut canvas, Rect::new(0.0, 0.0, 8.0, 16.0), ink);
        assert_eq!(FRAME_ROWS.with(std::cell::Cell::get), 0);
    }
}
