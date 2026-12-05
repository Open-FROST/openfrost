//! These helpers build shapes and read pixels for the drawing tests.

#![allow(dead_code)]

use ofw_raster::{Canvas, Color, Path};

pub const NAVY: Color = Color::hex(0x102F3B);
pub const OPAQUE_NAVY: u32 = 0xFF10_2F3B;

pub fn alpha(pixel: u32) -> u8 {
    (pixel >> 24) as u8
}

/// `covered` sums the alpha of every pixel, in whole pixels.
pub fn covered(canvas: &Canvas) -> f32 {
    let alphas = canvas.pixels().iter().map(|&pixel| alpha(pixel));
    alphas.map(|a| f32::from(a) / 255.0).sum()
}

pub fn assert_alpha(canvas: &Canvas, x: u32, y: u32, expected: u8) {
    let actual = alpha(canvas.pixel(x, y));
    assert!(
        actual.abs_diff(expected) <= 1,
        "pixel ({x}, {y}) has alpha {actual}, not {expected}"
    );
}

/// `assert_navy_where` checks that every pixel `inside` holds opaque navy and every other pixel
/// is transparent.
pub fn assert_navy_where(canvas: &Canvas, inside: impl Fn(u32, u32) -> bool) {
    for y in 0..canvas.height() {
        for x in 0..canvas.width() {
            let expected = if inside(x, y) { OPAQUE_NAVY } else { 0 };
            assert_eq!(canvas.pixel(x, y), expected, "pixel ({x}, {y})");
        }
    }
}

/// `polygon` joins the points with lines into one closed contour.
pub fn polygon(points: &[(f32, f32)]) -> Path {
    let mut path = Path::new();
    path.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
    path.close();
    path
}

/// `shoelace` gives the area of a simple polygon.
pub fn shoelace(points: &[(f32, f32)]) -> f32 {
    let mut twice = 0.0;
    for (i, &(x0, y0)) in points.iter().enumerate() {
        let (x1, y1) = points[(i + 1) % points.len()];
        twice += x0 * y1 - x1 * y0;
    }
    twice.abs() / 2.0
}

/// `circle` approximates a circle with eight quadratic curves, one per 45 degrees.
pub fn circle(cx: f32, cy: f32, r: f32) -> Path {
    let step = std::f32::consts::FRAC_PI_4;
    let reach = r / (step / 2.0).cos();
    let mut path = Path::new();
    path.move_to(cx + r, cy);
    for i in 0..8 {
        let mid = (i as f32 + 0.5) * step;
        let end = (i + 1) as f32 * step;
        path.quad_to(
            cx + reach * mid.cos(),
            cy + reach * mid.sin(),
            cx + r * end.cos(),
            cy + r * end.sin(),
        );
    }
    path.close();
    path
}
