//! This module computes glyph cells and paints [`TextField`] chrome, selection, text and caret.

use ofw_font::Font;
use ofw_raster::Color;

use super::buffer::scalar_to_byte;
use super::{TextField, PAD_X};
use crate::fonts::measure_cells;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};

const BORDER_NORMAL: f32 = 1.0;
const BORDER_INVALID: f32 = 2.0;
const SEL_BORDER: f32 = 1.0;
const CARET_WIDTH: f32 = 1.0;
const UNDERLINE_HEIGHT: f32 = 1.0;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;
const HALF: f32 = 0.5;

pub(super) fn caret_x(cells: &[(f32, f32)], width: f32, pos: usize) -> f32 {
    cells.get(pos).map_or(width, |&(x, _)| x)
}

impl TextField {
    pub(super) fn hit_offset(&self, font: &Font, pt: f32, local_x: f32) -> usize {
        let safe = self.buf.safe_display();
        let (cells, _) = measure_cells(font, &safe, pt);
        let text_x = local_x - PAD_X + self.scroll_x;
        if text_x <= 0.0 {
            return 0;
        }
        for (i, &(x, w)) in cells.iter().enumerate() {
            if w > 0.0 && text_x < x + w * HALF {
                return i;
            }
        }
        cells.len()
    }

    pub(super) fn sync_scroll(&mut self, font: &Font, pt: f32) {
        let inner_w = (self.size.w - PAD_X * 2.0).max(0.0);
        if inner_w <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let safe = self.buf.safe_display();
        let (cells, width) = measure_cells(font, &safe, pt);
        let cx_pos = caret_x(&cells, width, self.buf.active_caret());
        if cx_pos < self.scroll_x {
            self.scroll_x = cx_pos;
        } else if cx_pos + CARET_WIDTH > self.scroll_x + inner_w {
            self.scroll_x = (cx_pos + CARET_WIDTH - inner_w).max(0.0);
        }
        let max_scroll = (width + CARET_WIDTH - inner_w).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);
    }

    pub(crate) fn text_clip(&self, mut bounds: Rect) -> Rect {
        bounds.h = self.validation.field_height;
        bounds.inset(BORDER_INVALID)
    }

    pub(super) fn paint_field(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let mut bounds = self.local_rect();
        bounds.h = self.validation.field_height;
        self.paint_error(cx);
        self.paint_box(cx, bounds);
        let clip = self.text_clip(bounds);
        if clip.is_empty() {
            return;
        }
        cx.push_clip(clip);
        self.paint_contents(cx, bounds);
        cx.pop_clip();
    }

    fn paint_box(&self, cx: &mut PaintCx, bounds: Rect) {
        let theme = *cx.theme();
        if self.disabled {
            cx.fill_rounded_rect(bounds, CORNER_RADIUS, theme.surface);
            cx.stroke_dashed_rect(bounds, BORDER_NORMAL, DASH_LEN, DASH_GAP, theme.ink);
            return;
        }
        let (width, border) = if self.invalid || self.validation_error().is_some() {
            (BORDER_INVALID, theme.bad)
        } else {
            (BORDER_NORMAL, theme.ink)
        };
        paint_bordered(cx, bounds, width, border, theme.surface);
    }

    fn paint_contents(&self, cx: &mut PaintCx, bounds: Rect) {
        let theme = *cx.theme();
        let pt = theme.font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body);
        let line_h = font.line_metrics(pt).height().max(0.0);
        let text_y = bounds.y + (bounds.h - line_h).max(0.0) * HALF;
        let text_x = bounds.x + PAD_X - self.scroll_x;
        let safe = self.buf.safe_display();
        let (cells, width) = measure_cells(font, &safe, pt);

        self.paint_selection(cx, &cells, width, text_x, text_y, line_h);
        self.paint_text_or_placeholder(cx, bounds, &safe, &cells, (text_x, text_y));
        self.paint_preedit_underline(cx, &cells, width, text_x, text_y, line_h);
        self.paint_caret(cx, &cells, width, text_x, text_y, line_h);
    }

    fn paint_text_or_placeholder(
        &self,
        cx: &mut PaintCx,
        bounds: Rect,
        safe: &str,
        cells: &[(f32, f32)],
        origin: (f32, f32),
    ) {
        let theme = *cx.theme();
        if !safe.is_empty() {
            let vis_l = self.scroll_x - PAD_X;
            let vis_r = self.scroll_x + bounds.w - PAD_X;
            let (slice, dx) = visible_text_slice(safe, cells, vis_l, vis_r);
            if !slice.is_empty() {
                cx.draw_text(
                    slice,
                    Point::new(origin.0 + dx, origin.1),
                    TextStyle::Body,
                    theme.ink,
                );
            }
        } else if !self.placeholder.is_empty() {
            let at = Point::new(bounds.x + PAD_X, origin.1);
            cx.draw_text(&self.placeholder, at, TextStyle::Body, theme.muted_text);
        }
    }

    fn paint_selection(
        &self,
        cx: &mut PaintCx,
        cells: &[(f32, f32)],
        width: f32,
        text_x: f32,
        text_y: f32,
        line_h: f32,
    ) {
        let (start, end) = self.buf.active_selection();
        if start >= end {
            return;
        }
        let x0 = text_x + caret_x(cells, width, start);
        let x1 = text_x + caret_x(cells, width, end);
        let sel = Rect::new(x0, text_y, (x1 - x0).max(0.0), line_h);
        if sel.is_empty() {
            return;
        }
        let theme = *cx.theme();
        // Glacier on white requires a navy boundary and navy ink per WCAG 2.2 contrast rules.
        cx.fill_rect(sel, theme.accent);
        cx.stroke_rect(sel, SEL_BORDER, theme.ink);
    }

    fn paint_preedit_underline(
        &self,
        cx: &mut PaintCx,
        cells: &[(f32, f32)],
        width: f32,
        text_x: f32,
        text_y: f32,
        line_h: f32,
    ) {
        if self.disabled || !cx.is_focused(self.id) {
            return;
        }
        let Some((start, end)) = self.buf.marked_range() else {
            return;
        };
        let x0 = text_x + caret_x(cells, width, start);
        let x1 = text_x + caret_x(cells, width, end);
        let bar = Rect::new(
            x0,
            text_y + (line_h - UNDERLINE_HEIGHT).max(0.0),
            (x1 - x0).max(0.0),
            UNDERLINE_HEIGHT,
        );
        cx.fill_rect(bar, cx.theme().ink);
    }

    fn paint_caret(
        &self,
        cx: &mut PaintCx,
        cells: &[(f32, f32)],
        width: f32,
        text_x: f32,
        text_y: f32,
        line_h: f32,
    ) {
        if self.disabled || !cx.is_focused(self.id) {
            return;
        }
        let x = text_x + caret_x(cells, width, self.buf.active_caret());
        let bar = Rect::new(x, text_y, CARET_WIDTH, line_h);
        cx.fill_rect(bar, cx.theme().ink);
    }
}

fn visible_text_slice<'a>(
    safe: &'a str,
    cells: &[(f32, f32)],
    vis_l: f32,
    vis_r: f32,
) -> (&'a str, f32) {
    let mut start = cells
        .iter()
        .position(|&(x, w)| x + w >= vis_l)
        .unwrap_or(cells.len());
    while start > 0 && cells.get(start).is_some_and(|c| c.1 == 0.0) {
        start -= 1;
    }
    let mut end = cells[start..]
        .iter()
        .position(|&(x, _)| x > vis_r)
        .map_or(cells.len(), |off| start + off);
    while end < cells.len() && cells[end].1 == 0.0 {
        end += 1;
    }
    if start >= end {
        return ("", 0.0);
    }
    let dx = if start == 0 { 0.0 } else { cells[start].0 };
    (
        &safe[scalar_to_byte(safe, start)..scalar_to_byte(safe, end)],
        dx,
    )
}

fn paint_bordered(cx: &mut PaintCx, bounds: Rect, width: f32, border: Color, fill: Color) {
    cx.fill_rounded_rect(bounds, CORNER_RADIUS, border);
    let inner = bounds.inset(width);
    if !inner.is_empty() {
        cx.fill_rounded_rect(inner, (CORNER_RADIUS - width).max(0.0), fill);
    }
}

impl TextField {
    pub(super) fn layout_error(
        &mut self,
        cx: &super::LayoutCx,
        w: f32,
        h: f32,
        max: f32,
    ) -> crate::Size {
        self.validation.field_height = h;
        self.validation.lines.clear();
        let Some(reason) = self.validation_error() else {
            return crate::Size::new(w, h);
        };
        let style = TextStyle::Small;
        let font = cx.fonts().for_style(style);
        self.validation.lines =
            ofw_font::wrap(font, reason, cx.theme().font_size(style), w.max(1.0));
        let extra = cx.line_height(style) * self.validation.lines.len() as f32;
        crate::Size::new(w, (h + extra).min(max))
    }

    fn paint_error(&self, cx: &mut PaintCx) {
        if self.validation_error().is_none() {
            return;
        }
        let style = TextStyle::Small;
        let font = cx.fonts().for_style(style);
        let step = font.line_metrics(cx.theme().font_size(style)).height();
        let mut y = self.validation.field_height;
        cx.push_clip(self.local_rect());
        for line in &self.validation.lines {
            cx.draw_text(line, Point::new(0.0, y), style, cx.theme().bad);
            y += step;
        }
        cx.pop_clip();
    }
}
