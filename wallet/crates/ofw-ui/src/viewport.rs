//! This module keeps the viewport, the display scale and the pixel buffer inside the rasterizer's
//! limits.

use ofw_raster::{Canvas, MAX_PIXELS, MAX_SIDE};

use crate::geometry::{non_neg, Size};

pub(crate) const DEFAULT_SCALE: f32 = 1.0;
const MIN_SCALE: f32 = 0.25;
const MAX_SCALE: f32 = 8.0;
const MIN_CANVAS_SIDE: u32 = 1;

pub(crate) fn clamp_viewport(size: Size, scale: f32) -> Size {
    let s = f64::from(scale);
    let max_side = (f64::from(MAX_SIDE) / s).floor();
    let mut w = f64::from(non_neg(size.w)).min(max_side);
    let mut h = f64::from(non_neg(size.h)).min(max_side);
    let max_pixels = MAX_PIXELS as f64;
    let area = |w: f64, h: f64| device_side(w, s) * device_side(h, s);
    if area(w, h) > max_pixels {
        let ratio = (max_pixels / area(w, h)).sqrt();
        w = (w * ratio).floor();
        h = (h * ratio).floor();
    }
    // Rounding each side to whole device pixels can still overshoot the limit by a few pixels.
    while area(w, h) > max_pixels {
        if w >= h {
            w = (w - 1.0).max(0.0);
        } else {
            h = (h - 1.0).max(0.0);
        }
    }
    Size::new(w as f32, h as f32)
}

pub(crate) fn allocate_canvas(size: Size, scale: f32) -> Canvas {
    let s = f64::from(scale);
    let w = device_side(f64::from(size.w), s) as u32;
    let h = device_side(f64::from(size.h), s) as u32;
    Canvas::new(w, h)
        .or_else(|| Canvas::new(MIN_CANVAS_SIDE, MIN_CANVAS_SIDE))
        .expect("minimum canvas allocates")
}

pub(crate) fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(MIN_SCALE, MAX_SCALE)
    } else {
        DEFAULT_SCALE
    }
}

fn device_side(points: f64, scale: f64) -> f64 {
    (points * scale).round().max(f64::from(MIN_CANVAS_SIDE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamped_viewport_rounds_to_a_canvas_the_rasterizer_accepts() {
        let limit = MAX_PIXELS as f64;
        for (w, h, scale) in [
            (65_536.0, 4_111.0, 1.75),
            (65_536.0, 4_212.0, 2.5),
            (20_000.0, 20_000.0, 1.5),
            (20_000.0, 100.0, 1.0),
        ] {
            let size = clamp_viewport(Size::new(w, h), scale);
            let s = f64::from(scale);
            let (pw, ph) = (
                device_side(f64::from(size.w), s),
                device_side(f64::from(size.h), s),
            );
            assert!(pw <= f64::from(MAX_SIDE) && ph <= f64::from(MAX_SIDE));
            assert!(pw * ph <= limit, "{w}x{h} at {scale} gives {pw}x{ph}");
            let fits = f64::from(w) * s * f64::from(h) * s <= limit;
            assert!(
                fits || pw * ph > limit * 0.99,
                "{w}x{h} at {scale} shrank too far"
            );
        }
    }
}
