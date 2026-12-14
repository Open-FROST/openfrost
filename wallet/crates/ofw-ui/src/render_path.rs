//! This module holds clip management and vector path filling on [`PaintCx`].

use ofw_raster::{fill_path, Color, Path};

use super::PaintCx;
use crate::geometry::Rect;
use crate::widgets::whole::encloses;

impl PaintCx<'_> {
    /// `fill_path` fills `path` in local logical coordinates, scaling points in `f64` before
    /// mapping them into device pixels.
    pub fn fill_path(&mut self, path: &Path, color: Color) {
        if !self.origin.is_finite() || !self.scale.is_finite() || self.scale <= 0.0 {
            return;
        }
        let ox = f64::from(self.origin.x);
        let oy = f64::from(self.origin.y);
        let scale = f64::from(self.scale);
        let device = path.map(|x, y| {
            let dx = (f64::from(x) + ox) * scale;
            let dy = (f64::from(y) + oy) * scale;
            (dx as f32, dy as f32)
        });
        fill_path(self.canvas, &device, color);
    }

    /// `push_clip` clips drawing to `rect` in local logical coordinates.
    pub fn push_clip(&mut self, rect: Rect) {
        let win = rect.translate(self.origin);
        let next = match self.clip_rects.last().copied() {
            Some(prev) => prev.intersect(win).unwrap_or(Rect::ZERO),
            None => win,
        };
        let device = win.to_device(self.scale);
        self.canvas.push_clip(device);
        self.clip_rects.push(next);
        self.clip_depth += 1;
    }

    /// `pop_clip` restores the previous clip rectangle within the active paint scope.
    pub fn pop_clip(&mut self) {
        if self.clip_depth > self.clip_floor {
            self.canvas.pop_clip();
            let _ = self.clip_rects.pop();
            self.clip_depth -= 1;
        }
    }

    pub(super) fn unwind_clips(&mut self, target: usize) {
        while self.clip_depth > target {
            self.canvas.pop_clip();
            let _ = self.clip_rects.pop();
            self.clip_depth -= 1;
        }
    }

    pub(super) fn active_clip(&self) -> Option<Rect> {
        self.clip_rects.last().copied()
    }

    /// `shows_whole` reports whether the active clip and the canvas show all of `rect`, given in
    /// local points. A painter checks it before drawing a value that a cut would change.
    pub(crate) fn shows_whole(&self, rect: Rect) -> bool {
        if !(self.scale.is_finite() && self.scale > 0.0) {
            return false;
        }
        let (w, h) = (self.canvas.width() as f32, self.canvas.height() as f32);
        let canvas = Rect::new(0.0, 0.0, w / self.scale, h / self.scale);
        let view = match self.active_clip() {
            Some(clip) => clip.intersect(canvas),
            None => Some(canvas),
        };
        view.is_some_and(|v| encloses(v, rect.translate(self.origin)))
    }
}

pub(super) fn to_i32_exact(value: f64) -> Option<i32> {
    if !value.is_finite() || value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
        return None;
    }
    Some(value as i32)
}

#[cfg(test)]
mod tests {
    use ofw_font::GlyphCache;
    use ofw_raster::{Canvas, Color, Path};

    use crate::access::NodeIdMap;
    use crate::access_record::Records;
    use crate::geometry::Point;
    use crate::render::{Fonts, PaintCx, PaintFocus};
    use crate::theme::Theme;

    fn test_canvas(w: u32, h: u32, bg: Color) -> Canvas {
        let mut canvas = Canvas::new(w, h).expect("canvas");
        canvas.clear(bg);
        canvas
    }

    fn opaque_px(color: Color) -> u32 {
        (u32::from(color.a) << 24)
            | (u32::from(color.r) << 16)
            | (u32::from(color.g) << 8)
            | u32::from(color.b)
    }

    fn unit_square() -> Path {
        let mut sq = Path::new();
        sq.move_to(0.0, 0.0)
            .line_to(4.0, 0.0)
            .line_to(4.0, 4.0)
            .line_to(0.0, 4.0)
            .close();
        sq
    }

    #[test]
    fn fill_path_scales_and_translates_in_f64() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let (id_map, records) = (NodeIdMap::new(), Records::default());
        let focus = PaintFocus {
            focused: None,
            capture: None,
            id_map: &id_map,
            records: &records,
        };
        let sq = unit_square();
        let mut c2 = test_canvas(24, 24, theme.surface);
        let mut g = GlyphCache::new();
        let mut cx = PaintCx::new(&mut c2, &theme, &fonts, &mut g, 2.0, focus);
        cx.with_origin(Point::new(2.0, 3.0), |cx| cx.fill_path(&sq, theme.ink));
        drop(cx);
        let (ink, bg) = (opaque_px(theme.ink), opaque_px(theme.surface));
        assert_eq!(c2.pixel(4, 6), ink);
        assert_eq!(c2.pixel(11, 13), ink);
        assert_eq!(c2.pixel(3, 6), bg);
    }

    #[test]
    fn fill_path_ignores_non_finite_scale() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let (id_map, records) = (NodeIdMap::new(), Records::default());
        let focus = PaintFocus {
            focused: None,
            capture: None,
            id_map: &id_map,
            records: &records,
        };
        let mut bad = test_canvas(16, 16, theme.surface);
        let mut g = GlyphCache::new();
        let mut cx = PaintCx::new(&mut bad, &theme, &fonts, &mut g, f32::NAN, focus);
        cx.fill_path(&unit_square(), theme.ink);
        drop(cx);
        let bg = opaque_px(theme.surface);
        assert!(bad.pixels().iter().all(|&p| p == bg));
    }
}
