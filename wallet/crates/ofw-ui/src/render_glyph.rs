//! This module adds single-glyph drawing and dashed border helpers on [`PaintCx`].

use ofw_font::GlyphId;
use ofw_raster::{draw_mask, Color};

use super::{to_i32_exact, PaintCx};
use crate::geometry::{round_device, Point, Rect};
use crate::theme::TextStyle;

#[cfg(test)]
thread_local! {
    static DRAW_GLYPH_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DRAW_TEXT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn record_draw_text() {
    DRAW_TEXT_CALLS.with(|count| count.set(count.get().saturating_add(1)));
}

#[cfg(test)]
fn record_draw_glyph() {
    DRAW_GLYPH_CALLS.with(|count| count.set(count.get().saturating_add(1)));
}

#[cfg(test)]
pub(crate) fn take_draw_glyph_calls() -> usize {
    DRAW_GLYPH_CALLS.with(|count| count.replace(0))
}

#[cfg(test)]
pub(crate) fn take_draw_text_calls() -> usize {
    DRAW_TEXT_CALLS.with(|count| count.replace(0))
}

impl PaintCx<'_> {
    /// `draw_glyph` draws one cached `glyph` mask with its top-left pen position at `at` in local
    /// logical points. It avoids line layout and string allocations.
    pub fn draw_glyph(&mut self, glyph: GlyphId, at: Point, style: TextStyle, color: Color) {
        #[cfg(test)]
        record_draw_glyph();
        let px = self.theme.font_size(style) * self.scale;
        if !self.origin.is_finite() || !at.is_finite() || !px.is_finite() || px <= 0.0 {
            return;
        }
        let font = self.fonts.for_style(style);
        let scale = f64::from(self.scale);
        let start_x = (f64::from(self.origin.x) + f64::from(at.x)) * scale;
        let baseline = round_device(
            (f64::from(self.origin.y) + f64::from(at.y)) * scale
                + f64::from(font.line_metrics(px).ascent),
        );
        let drawn = self.glyphs.glyph(font, glyph, px);
        let gx = round_device(start_x) + f64::from(drawn.left);
        let gy = baseline + f64::from(drawn.top);
        if let (Some(x), Some(y)) = (to_i32_exact(gx), to_i32_exact(gy)) {
            draw_mask(self.canvas, &drawn.mask, x, y, color);
        }
    }

    /// `stroke_dashed_rect` draws a dashed border inside `rect` in local logical points.
    pub(crate) fn stroke_dashed_rect(
        &mut self,
        rect: Rect,
        width: f32,
        dash: f32,
        gap: f32,
        color: Color,
    ) {
        let step = dash + gap;
        if rect.is_empty() || !width.is_finite() || width <= 0.0 || !step.is_finite() || step <= 0.0
        {
            return;
        }
        self.dash_horizontal(rect.x, rect.right(), rect.y, width, dash, step, color);
        let bottom_y = (rect.bottom() - width).max(rect.y);
        self.dash_horizontal(rect.x, rect.right(), bottom_y, width, dash, step, color);
        self.dash_vertical(rect.x, rect.y, rect.bottom(), width, dash, step, color);
        let right_x = (rect.right() - width).max(rect.x);
        self.dash_vertical(right_x, rect.y, rect.bottom(), width, dash, step, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn dash_horizontal(
        &mut self,
        start: f32,
        end: f32,
        y: f32,
        width: f32,
        dash: f32,
        step: f32,
        color: Color,
    ) {
        let mut x = start;
        while x < end {
            let w = dash.min(end - x);
            self.fill_rect(Rect::new(x, y, w, width), color);
            x += step;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dash_vertical(
        &mut self,
        x: f32,
        start: f32,
        end: f32,
        width: f32,
        dash: f32,
        step: f32,
        color: Color,
    ) {
        let mut y = start;
        while y < end {
            let h = dash.min(end - y);
            self.fill_rect(Rect::new(x, y, width, h), color);
            y += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use ofw_font::GlyphCache;
    use ofw_raster::Canvas;

    use super::{take_draw_glyph_calls, take_draw_text_calls};
    use crate::access::NodeIdMap;
    use crate::access_record::Records;
    use crate::geometry::Point;
    use crate::render::{Fonts, PaintCx, PaintFocus};
    use crate::theme::{TextStyle, Theme};

    fn blank_canvas(theme: &Theme) -> Canvas {
        let mut canvas = Canvas::new(32, 32).unwrap();
        canvas.clear(theme.surface);
        canvas
    }

    #[test]
    fn draw_glyph_matches_single_char_draw_text_and_tracks_counters() {
        let (theme, fonts, id_map, records) = (
            Theme::light(),
            Fonts::bundled(),
            NodeIdMap::new(),
            Records::default(),
        );
        let focus = PaintFocus {
            focused: None,
            id_map: &id_map,
            records: &records,
        };
        let (mut c1, mut c2) = (blank_canvas(&theme), blank_canvas(&theme));
        let (mut g1, mut g2) = (GlyphCache::new(), GlyphCache::new());
        let gid = fonts.for_style(TextStyle::Body).glyph('A');
        let at = Point::new(4.0, 4.0);

        let _ = (take_draw_glyph_calls(), take_draw_text_calls());
        PaintCx::new(&mut c1, &theme, &fonts, &mut g1, 1.0, focus).draw_glyph(
            gid,
            at,
            TextStyle::Body,
            theme.ink,
        );
        assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (1, 0));

        PaintCx::new(&mut c2, &theme, &fonts, &mut g2, 1.0, focus).draw_text(
            "A",
            at,
            TextStyle::Body,
            theme.ink,
        );
        assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (0, 1));
        assert_eq!(c1.pixels(), c2.pixels());
    }
}
