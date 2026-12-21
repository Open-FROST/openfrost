//! This module paints finite vector status and transport shapes through [`PaintCx::fill_path`].

use ofw_raster::{Color, Path};

use crate::geometry::Rect;
use crate::render::PaintCx;

const OCT_K: f32 = 0.414_213_57;
const OCT_D: f32 = std::f32::consts::FRAC_1_SQRT_2;

pub(crate) fn paint_file_symbol(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_poly(
        &mut path,
        sq,
        &[
            (0.16, 0.04),
            (0.58, 0.04),
            (0.84, 0.30),
            (0.84, 0.96),
            (0.16, 0.96),
        ],
    );
    cx.fill_path(&path, color);
}

/// `paint_check` draws a filled check mark inside `bounds`.
pub fn paint_check(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_poly(
        &mut path,
        sq,
        &[
            (0.14, 0.54),
            (0.26, 0.42),
            (0.42, 0.58),
            (0.76, 0.22),
            (0.88, 0.34),
            (0.42, 0.82),
        ],
    );
    cx.fill_path(&path, color);
}

/// `paint_clock` draws a hollow clock ring with two hands inside `bounds`.
pub fn paint_clock(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some((x0, y0, s)) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_ring(&mut path, x0 + s * 0.5, y0 + s * 0.5, s * 0.44, s * 0.30);
    add_rect(&mut path, (x0, y0, s), (0.44, 0.24, 0.12, 0.32));
    add_rect(&mut path, (x0, y0, s), (0.44, 0.46, 0.28, 0.12));
    cx.fill_path(&path, color);
}

/// `paint_hollow_circle` draws an unfilled circle ring inside `bounds`.
pub fn paint_hollow_circle(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some((x0, y0, s)) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_ring(&mut path, x0 + s * 0.5, y0 + s * 0.5, s * 0.42, s * 0.26);
    cx.fill_path(&path, color);
}

/// `paint_warning_triangle` draws a warning triangle with an exclamation cutout inside `bounds`.
pub fn paint_warning_triangle(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_poly(&mut path, sq, &[(0.50, 0.08), (0.94, 0.90), (0.06, 0.90)]);
    add_rect_ccw(&mut path, sq, (0.44, 0.34, 0.12, 0.28));
    add_rect_ccw(&mut path, sq, (0.44, 0.69, 0.12, 0.12));
    cx.fill_path(&path, color);
}

/// `paint_usb_symbol` draws a simplified USB plug mark inside `bounds`.
pub fn paint_usb_symbol(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_rect(&mut path, sq, (0.34, 0.10, 0.32, 0.26));
    add_rect_ccw(&mut path, sq, (0.40, 0.16, 0.07, 0.12));
    add_rect_ccw(&mut path, sq, (0.53, 0.16, 0.07, 0.12));
    add_rect(&mut path, sq, (0.24, 0.36, 0.52, 0.34));
    add_rect(&mut path, sq, (0.42, 0.70, 0.16, 0.22));
    cx.fill_path(&path, color);
}

/// `paint_qr_symbol` draws a compact three-finder QR emblem inside `bounds`.
pub fn paint_qr_symbol(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_finder(&mut path, sq, 0.08, 0.08);
    add_finder(&mut path, sq, 0.58, 0.08);
    add_finder(&mut path, sq, 0.08, 0.58);
    add_rect(&mut path, sq, (0.58, 0.58, 0.14, 0.14));
    add_rect(&mut path, sq, (0.78, 0.58, 0.14, 0.14));
    add_rect(&mut path, sq, (0.68, 0.78, 0.24, 0.14));
    cx.fill_path(&path, color);
}

/// `paint_nostr_symbol` draws a message bubble mark for Nostr relays inside `bounds`.
pub fn paint_nostr_symbol(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_poly(
        &mut path,
        sq,
        &[
            (0.10, 0.16),
            (0.90, 0.16),
            (0.90, 0.70),
            (0.44, 0.70),
            (0.22, 0.90),
            (0.22, 0.70),
            (0.10, 0.70),
        ],
    );
    add_rect_ccw(&mut path, sq, (0.24, 0.32, 0.52, 0.09));
    add_rect_ccw(&mut path, sq, (0.24, 0.48, 0.36, 0.09));
    cx.fill_path(&path, color);
}

/// `paint_filled_dot` draws a solid circle inside `bounds`.
pub fn paint_filled_dot(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some((x0, y0, s)) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_circle(&mut path, x0 + s * 0.5, y0 + s * 0.5, s * 0.40, true);
    cx.fill_path(&path, color);
}

/// `paint_chevron_right` draws a right-pointing chevron inside `bounds`.
pub fn paint_chevron_right(cx: &mut PaintCx, bounds: Rect, color: Color) {
    let Some(sq) = square_box(bounds) else {
        return;
    };
    let mut path = Path::new();
    add_poly(
        &mut path,
        sq,
        &[
            (0.32, 0.16),
            (0.46, 0.16),
            (0.76, 0.50),
            (0.46, 0.84),
            (0.32, 0.84),
            (0.60, 0.50),
        ],
    );
    cx.fill_path(&path, color);
}

fn square_box(bounds: Rect) -> Option<(f32, f32, f32)> {
    if bounds.is_empty() {
        return None;
    }
    let side = bounds.w.min(bounds.h);
    let x0 = bounds.x + (bounds.w - side) * 0.5;
    let y0 = bounds.y + (bounds.h - side) * 0.5;
    Some((x0, y0, side))
}

fn add_poly(path: &mut Path, (x0, y0, s): (f32, f32, f32), pts: &[(f32, f32)]) {
    let Some((&(u0, v0), rest)) = pts.split_first() else {
        return;
    };
    path.move_to(x0 + s * u0, y0 + s * v0);
    for &(u, v) in rest {
        path.line_to(x0 + s * u, y0 + s * v);
    }
    path.close();
}

fn add_rect(path: &mut Path, sq: (f32, f32, f32), (u, v, w, h): (f32, f32, f32, f32)) {
    add_poly(path, sq, &[(u, v), (u + w, v), (u + w, v + h), (u, v + h)]);
}

fn add_rect_ccw(path: &mut Path, sq: (f32, f32, f32), (u, v, w, h): (f32, f32, f32, f32)) {
    add_poly(path, sq, &[(u, v), (u, v + h), (u + w, v + h), (u + w, v)]);
}

fn add_finder(path: &mut Path, sq: (f32, f32, f32), u: f32, v: f32) {
    add_rect(path, sq, (u, v, 0.34, 0.34));
    add_rect_ccw(path, sq, (u + 0.08, v + 0.08, 0.18, 0.18));
    add_rect(path, sq, (u + 0.13, v + 0.13, 0.08, 0.08));
}

fn add_ring(path: &mut Path, cx: f32, cy: f32, outer: f32, inner: f32) {
    add_circle(path, cx, cy, outer, true);
    add_circle(path, cx, cy, inner, false);
}

fn add_circle(path: &mut Path, cx: f32, cy: f32, r: f32, cw: bool) {
    let sy = if cw { 1.0 } else { -1.0 };
    let segs: [(f32, f32, f32, f32); 8] = [
        (1.0, OCT_K, OCT_D, OCT_D),
        (OCT_K, 1.0, 0.0, 1.0),
        (-OCT_K, 1.0, -OCT_D, OCT_D),
        (-1.0, OCT_K, -1.0, 0.0),
        (-1.0, -OCT_K, -OCT_D, -OCT_D),
        (-OCT_K, -1.0, 0.0, -1.0),
        (OCT_K, -1.0, OCT_D, -OCT_D),
        (1.0, -OCT_K, 1.0, 0.0),
    ];
    path.move_to(cx + r, cy);
    for (cux, cuy, ux, uy) in segs {
        path.quad_to(
            cx + r * cux,
            cy + r * cuy * sy,
            cx + r * ux,
            cy + r * uy * sy,
        );
    }
    path.close();
}
