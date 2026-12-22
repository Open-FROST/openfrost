//! This module paints [`Button`] chrome and centred text labels.

use ofw_font::layout_line;
use ofw_raster::Color;

use super::{Button, PAD_X};
use crate::fonts::ellipsize;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};

const BORDER_NORMAL: f32 = 1.0;
const BORDER_PRESSED: f32 = 2.0;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;
const HALF: f32 = 0.5;

impl Button {
    pub(super) fn paint_button(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let bounds = self.local_rect();
        let text_color = self.paint_chrome(cx, bounds);
        paint_centered_label(cx, bounds, &self.label, self.text_style(), text_color);
        if cx.is_focused(self.id) {
            cx.record_focus_rect(bounds, self.focus_ring);
        }
    }

    fn paint_chrome(&self, cx: &mut PaintCx, bounds: Rect) -> Color {
        let theme = *cx.theme();
        if self.disabled {
            cx.fill_rounded_rect(bounds, CORNER_RADIUS, theme.surface);
            cx.stroke_dashed_rect(bounds, BORDER_NORMAL, DASH_LEN, DASH_GAP, theme.ink);
            return theme.ink;
        }
        if self.pressed && cx.has_pointer_capture(self.id) {
            paint_bordered(cx, bounds, BORDER_PRESSED, theme.ink, theme.accent);
            return theme.ink;
        }
        if self.primary {
            cx.fill_rounded_rect(bounds, CORNER_RADIUS, theme.ink);
            return theme.surface;
        }
        paint_bordered(cx, bounds, BORDER_NORMAL, theme.ink, theme.surface);
        theme.ink
    }
}

fn paint_bordered(cx: &mut PaintCx, bounds: Rect, width: f32, border: Color, fill: Color) {
    cx.fill_rounded_rect(bounds, CORNER_RADIUS, border);
    let inner = bounds.inset(width);
    if !inner.is_empty() {
        cx.fill_rounded_rect(inner, (CORNER_RADIUS - width).max(0.0), fill);
    }
}

fn paint_centered_label(
    cx: &mut PaintCx,
    bounds: Rect,
    label: &str,
    style: TextStyle,
    color: Color,
) {
    let inner_w = (bounds.w - PAD_X * 2.0).max(0.0);
    let clip = bounds.inset(BORDER_PRESSED);
    if inner_w <= 0.0 || clip.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, label, pt, inner_w);
    if shown.is_empty() {
        return;
    }
    let line_w = layout_line(font, &shown, pt).width;
    let line_h = font.line_metrics(pt).height();
    let x = bounds.x + (bounds.w - line_w).max(0.0) * HALF;
    let y = bounds.y + (bounds.h - line_h).max(0.0) * HALF;
    cx.push_clip(clip);
    cx.draw_text(&shown, Point::new(x, y), style, color);
    cx.pop_clip();
}
