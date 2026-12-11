//! This module adds uncached single-glyph drawing and bounded dashed borders on [`PaintCx`].

use ofw_font::GlyphId;
use ofw_raster::{fill_path, Color};

use super::{to_i32_exact, PaintCx};
use crate::geometry::{round_device, Point, Rect};
use crate::theme::TextStyle;

const MAX_GLYPH_PX: f32 = 2048.0;

#[derive(Clone, Copy)]
struct DashStyle {
    width: f32,
    pattern: (f64, f64),
    color: Color,
}

type DashEdge = (bool, f32, (f32, f32), (f64, f64));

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
    /// `draw_glyph` draws one `glyph` outline directly onto the canvas at `at` in local logical
    /// points. It avoids line layout, string allocations and glyph-cache entries.
    pub fn draw_glyph(&mut self, glyph: GlyphId, at: Point, style: TextStyle, color: Color) {
        #[cfg(test)]
        record_draw_glyph();
        let px = self.theme.font_size(style) * self.scale;
        if !self.origin.is_finite()
            || !at.is_finite()
            || !px.is_finite()
            || px <= 0.0
            || px > MAX_GLYPH_PX
        {
            return;
        }
        let font = self.fonts.for_style(style);
        let scale = f64::from(self.scale);
        let pen_x = round_device((f64::from(self.origin.x) + f64::from(at.x)) * scale);
        let baseline = round_device(
            (f64::from(self.origin.y) + f64::from(at.y)) * scale
                + f64::from(font.line_metrics(px).ascent),
        );
        let (Some(gx), Some(gy)) = (to_i32_exact(pen_x), to_i32_exact(baseline)) else {
            return;
        };
        let font_scale = px / f32::from(font.units_per_em());
        let path = font
            .outline(glyph)
            .map(|x, y| (x * font_scale + gx as f32, y * font_scale + gy as f32));
        fill_path(self.canvas, &path, color);
    }

    /// `stroke_dashed_rect` draws a bounded dashed border inside `rect` in local logical points.
    pub(crate) fn stroke_dashed_rect(
        &mut self,
        rect: Rect,
        width: f32,
        dash: f32,
        gap: f32,
        color: Color,
    ) {
        let Some(pattern) = self.valid_dash_pattern(rect, width, dash, gap) else {
            return;
        };
        let style = DashStyle {
            width,
            pattern,
            color,
        };
        let (vis_x, vis_y) = self.visible_local_span();
        let (h, v) = ((rect.x, rect.right()), (rect.y, rect.bottom()));
        let bottom = (rect.bottom() - width).max(rect.y);
        let right = (rect.right() - width).max(rect.x);
        self.dash_edge((true, rect.y, h, vis_x), style);
        self.dash_edge((true, bottom, h, vis_x), style);
        self.dash_edge((false, rect.x, v, vis_y), style);
        self.dash_edge((false, right, v, vis_y), style);
    }

    fn valid_dash_pattern(
        &self,
        rect: Rect,
        width: f32,
        dash: f32,
        gap: f32,
    ) -> Option<(f64, f64)> {
        let ok = !rect.is_empty()
            && self.origin.is_finite()
            && self.scale.is_finite()
            && self.scale > 0.0
            && width.is_finite()
            && width > 0.0
            && dash.is_finite()
            && dash > 0.0
            && gap.is_finite()
            && gap >= 0.0;
        let (dash, step) = (f64::from(dash), f64::from(dash) + f64::from(gap));
        (ok && step * f64::from(self.scale) >= 0.5).then_some((dash, step))
    }

    fn visible_local_span(&self) -> ((f64, f64), (f64, f64)) {
        let scale = f64::from(self.scale);
        let ox = f64::from(self.origin.x);
        let oy = f64::from(self.origin.y);
        let x = (-ox, f64::from(self.canvas.width()) / scale - ox);
        let y = (-oy, f64::from(self.canvas.height()) / scale - oy);
        (x, y)
    }

    fn dash_edge(&mut self, (horizontal, fixed, span, vis): DashEdge, style: DashStyle) {
        let (s, e) = (f64::from(span.0), f64::from(span.1));
        let (dash, step) = style.pattern;
        let (vis_s, vis_e) = (s.max(vis.0 - step), e.min(vis.1));
        if vis_s >= vis_e {
            return;
        }
        let mut pos = s + ((vis_s - s) / step).floor().max(0.0) * step;
        while pos < vis_e {
            let p0 = pos.max(s);
            let len = (pos + dash).min(vis_e) - p0;
            if len > 0.0 {
                let (x, y, w, h) = if horizontal {
                    (p0 as f32, fixed, len as f32, style.width)
                } else {
                    (fixed, p0 as f32, style.width, len as f32)
                };
                self.fill_rect(Rect::new(x, y, w, h), style.color);
            }
            let next = pos + step;
            if next <= pos || !next.is_finite() {
                break;
            }
            pos = next;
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
    use crate::geometry::{Point, Rect};
    use crate::render::{Fonts, PaintCx, PaintFocus};
    use crate::theme::{TextStyle, Theme};

    fn blank_canvas(theme: &Theme) -> Canvas {
        let mut canvas = Canvas::new(32, 32).unwrap();
        canvas.clear(theme.surface);
        canvas
    }

    #[test]
    fn draw_glyph_matches_single_char_draw_text_and_leaves_cache_empty() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let (id_map, records) = (NodeIdMap::new(), Records::default());
        let focus = PaintFocus {
            focused: None,
            capture: None,
            id_map: &id_map,
            records: &records,
        };
        let (mut c1, mut c2) = (blank_canvas(&theme), blank_canvas(&theme));
        let (mut g1, mut g2) = (GlyphCache::new(), GlyphCache::new());
        let (gid, at) = (
            fonts.for_style(TextStyle::Body).glyph('A'),
            Point::new(4.0, 4.0),
        );

        let _ = (take_draw_glyph_calls(), take_draw_text_calls());
        let mut cx1 = PaintCx::new(&mut c1, &theme, &fonts, &mut g1, 1.0, focus);
        cx1.draw_glyph(gid, at, TextStyle::Body, theme.ink);
        drop(cx1);
        assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (1, 0));

        let mut cx2 = PaintCx::new(&mut c2, &theme, &fonts, &mut g2, 1.0, focus);
        cx2.draw_text("A", at, TextStyle::Body, theme.ink);
        drop(cx2);
        assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (0, 1));
        assert_eq!(c1.pixels(), c2.pixels());
        assert_eq!(format!("{g1:?}"), "GlyphCache { glyphs: {}, bytes: 0 }");
    }

    #[test]
    fn stroke_dashed_rect_terminates_on_extreme_coords_and_bad_patterns() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let (id_map, records) = (NodeIdMap::new(), Records::default());
        let focus = PaintFocus {
            focused: None,
            capture: None,
            id_map: &id_map,
            records: &records,
        };
        let mut canvas = blank_canvas(&theme);
        let mut glyphs = GlyphCache::new();
        let mut cx = PaintCx::new(&mut canvas, &theme, &fonts, &mut glyphs, 1.0, focus);
        cx.stroke_dashed_rect(
            Rect::new(-3.0e9, 0.0, 400.0, 32.0),
            1.0,
            4.0,
            3.0,
            theme.ink,
        );
        cx.stroke_dashed_rect(Rect::new(0.0, 0.0, 1.0e20, 32.0), 1.0, 4.0, 3.0, theme.ink);
        cx.stroke_dashed_rect(Rect::new(0.0, 0.0, 32.0, 32.0), 1.0, 0.0, 3.0, theme.ink);
        cx.stroke_dashed_rect(Rect::new(0.0, 0.0, 32.0, 32.0), 1.0, 4.0, -1.0, theme.ink);
        cx.stroke_dashed_rect(
            Rect::new(0.0, 0.0, 32.0, 32.0),
            1.0,
            f32::MIN_POSITIVE,
            0.0,
            theme.ink,
        );
    }
}
