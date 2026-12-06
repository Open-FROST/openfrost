//! This module paints the sticky header row, sort indicator and virtualized body rows of [`Table`].

use ofw_font::{display_safe, ellipsize, layout_line};

use super::{Align, Column, Table, EMPTY_TABLE_STATUS};
use crate::access::SortDirection;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH};

pub(super) const MAX_CELL_CHARS: usize = 512;
const CELL_PAD_X: f32 = 8.0;
const DIVIDER_WIDTH: f32 = 1.0;
const SELECTION_BORDER_WIDTH: f32 = 2.0;
const HALF: f32 = 0.5;
const ARROW_RESERVE: f32 = 14.0;
const ARROW_STEPS: usize = 5;
const ARROW_STEP_WIDTH: f32 = 2.0;
const ARROW_STEP_HEIGHT: f32 = 1.0;
const ARROW_BASE_WIDTH: f32 = 1.0;
const CHECK_MARGIN_X: f32 = 5.0;
const CHECK_STROKE: f32 = 2.0;
const CHECK_HEIGHT: f32 = 7.0;
const CHECK_TEXT_RESERVE: f32 = 10.0;
const CHECK_POINTS: [(f32, f32); 7] = [
    (0.0, 3.0),
    (1.0, 4.0),
    (2.0, 5.0),
    (3.0, 4.0),
    (4.0, 3.0),
    (5.0, 2.0),
    (6.0, 1.0),
];

impl Table {
    pub(super) fn paint_table(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        cx.fill_rect(
            Rect::from_origin_size(Point::ZERO, self.size),
            cx.theme().surface,
        );
        self.paint_header(cx);
        self.paint_body(cx);
    }

    fn paint_header(&self, cx: &mut PaintCx) {
        let header_h = self.header_height.min(self.size.h);
        let header_rect = Rect::new(0.0, 0.0, self.size.w, header_h);
        if header_rect.is_empty() {
            return;
        }
        cx.push_clip(header_rect);
        cx.fill_rect(header_rect, cx.theme().surface_alt);
        let mut x = 0.0_f64;
        for (idx, col) in self.columns.iter().enumerate() {
            let cell = Rect::new(self.column_x(x), 0.0, col.width, header_h);
            let sort = self.sort.and_then(|(sc, dir)| (sc == idx).then_some(dir));
            paint_header_cell(cx, cell, col, sort);
            x += f64::from(col.width);
        }
        let line_y = (header_h - DIVIDER_WIDTH).max(0.0);
        cx.fill_rect(
            Rect::new(0.0, line_y, self.size.w, DIVIDER_WIDTH),
            cx.theme().line,
        );
        cx.pop_clip();
    }

    fn paint_body(&self, cx: &mut PaintCx) {
        let body_rect = Rect::new(0.0, self.header_height, self.size.w, self.body_height());
        if body_rect.is_empty() {
            return;
        }
        let body_focused = cx.is_focused(self.id);
        let active_row = self.resolved_active_row();
        cx.push_clip(body_rect);
        if self.model.rows() == 0 {
            paint_empty_status(cx, body_rect);
            if body_focused {
                paint_focus_mark(cx, body_rect);
            }
        } else {
            for row in self.visible_row_range() {
                let row_focused = body_focused && active_row == Some(row);
                self.paint_row(cx, row, body_rect, row_focused);
            }
        }
        if body_focused {
            // The table draws its own inset focus mark so sticky headers never cover the mark.
            cx.record_focus_rect(Rect::ZERO, FocusRingStyle::Default);
        }
        cx.pop_clip();
    }

    fn paint_row(&self, cx: &mut PaintCx, row: usize, body_rect: Rect, focused: bool) {
        let row_y = self.header_height
            + (f64::from(self.row_height) * row as f64 - f64::from(self.scroll_y)) as f32;
        let row_rect = Rect::new(0.0, row_y, self.size.w, self.row_height);
        let selected = self.selected.contains(&self.model.row_key(row));
        paint_row_background(cx, row_rect, row, selected);
        if selected {
            self.paint_row_check_mark(cx, row_rect);
        }
        self.paint_row_cells(cx, row, row_y, body_rect, selected);
        if focused {
            paint_focus_mark(cx, row_rect);
        }
    }

    fn paint_row_check_mark(&self, cx: &mut PaintCx, row_rect: Rect) {
        let clip_w = self
            .columns
            .first()
            .map_or(row_rect.w, |col| col.width.min(row_rect.w));
        let clip = Rect::new(row_rect.x, row_rect.y, clip_w, row_rect.h);
        if clip.is_empty() {
            return;
        }
        cx.push_clip(clip);
        paint_check_mark(cx, row_rect);
        cx.pop_clip();
    }

    fn paint_row_cells(
        &self,
        cx: &mut PaintCx,
        row: usize,
        row_y: f32,
        body_rect: Rect,
        selected: bool,
    ) {
        let mut x = 0.0_f64;
        for (col_idx, col) in self.columns.iter().enumerate() {
            let cell_rect = Rect::new(self.column_x(x), row_y, col.width, self.row_height);
            if cell_rect.intersect(body_rect).is_some() {
                let raw = self.model.cell(row, col_idx);
                let extra_left = if selected && col_idx == 0 {
                    CHECK_TEXT_RESERVE
                } else {
                    0.0
                };
                paint_body_cell(cx, cell_rect, col.align, extra_left, &raw);
            }
            x += f64::from(col.width);
        }
    }
}

pub(super) fn paint_focus_mark(cx: &mut PaintCx, rect: Rect) {
    let (outer, sep) = cx.theme().focus_colors(FocusRingStyle::Default);
    cx.stroke_rect(rect, FOCUS_RING_WIDTH, outer);
    let inner = rect.inset(FOCUS_RING_WIDTH);
    if !inner.is_empty() {
        cx.stroke_rect(inner, FOCUS_SEPARATION_WIDTH, sep);
    }
}

fn paint_check_mark(cx: &mut PaintCx, row_rect: Rect) {
    let x0 = row_rect.x + CHECK_MARGIN_X;
    let y0 = row_rect.y + (row_rect.h - CHECK_HEIGHT).max(0.0) * HALF;
    let ink = cx.theme().ink;
    for (dx, dy) in CHECK_POINTS {
        let stroke = Rect::new(x0 + dx, y0 + dy, CHECK_STROKE, CHECK_STROKE);
        cx.fill_rect(stroke, ink);
    }
}

fn paint_row_background(cx: &mut PaintCx, rect: Rect, row: usize, selected: bool) {
    let theme = *cx.theme();
    if selected {
        // Glacier selection fills carry a two-point navy border to satisfy UI contrast on white.
        cx.fill_rect(rect, theme.accent);
        cx.stroke_rect(rect, SELECTION_BORDER_WIDTH, theme.ink);
    } else if row % 2 == 1 {
        cx.fill_rect(rect, theme.surface_alt);
    }
}

fn paint_header_cell(cx: &mut PaintCx, rect: Rect, col: &Column, sort: Option<SortDirection>) {
    if rect.is_empty() {
        return;
    }
    cx.push_clip(rect);
    let reserve = if sort.is_some() { ARROW_RESERVE } else { 0.0 };
    let text_w = (rect.w - CELL_PAD_X * 2.0 - reserve).max(0.0);
    let safe = display_safe(&col.title, MAX_CELL_CHARS);
    draw_aligned_text(
        cx,
        Rect::new(rect.x + CELL_PAD_X, rect.y, text_w, rect.h),
        col.align,
        TextStyle::Strong,
        &safe,
    );
    if let Some(dir) = sort {
        paint_sort_arrow(cx, rect, dir);
    }
    let divider_x = (rect.right() - DIVIDER_WIDTH).max(rect.x);
    cx.fill_rect(
        Rect::new(divider_x, rect.y, DIVIDER_WIDTH, rect.h),
        cx.theme().line,
    );
    cx.pop_clip();
}

fn paint_sort_arrow(cx: &mut PaintCx, header_rect: Rect, dir: SortDirection) {
    let total_h = ARROW_STEPS as f32 * ARROW_STEP_HEIGHT;
    let max_w = ARROW_BASE_WIDTH + (ARROW_STEPS.saturating_sub(1) as f32) * ARROW_STEP_WIDTH;
    let center_x = header_rect.right() - CELL_PAD_X - max_w * HALF;
    let start_y = header_rect.y + (header_rect.h - total_h).max(0.0) * HALF;
    let ink = cx.theme().ink;
    for step in 0..ARROW_STEPS {
        let rank = match dir {
            SortDirection::Ascending => step,
            SortDirection::Descending => ARROW_STEPS - 1 - step,
        };
        let w = ARROW_BASE_WIDTH + (rank as f32) * ARROW_STEP_WIDTH;
        let bar = Rect::new(
            center_x - w * HALF,
            start_y + (step as f32) * ARROW_STEP_HEIGHT,
            w,
            ARROW_STEP_HEIGHT,
        );
        cx.fill_rect(bar, ink);
    }
}

fn paint_body_cell(cx: &mut PaintCx, rect: Rect, align: Align, extra_left: f32, raw: &str) {
    if rect.is_empty() {
        return;
    }
    // Every cell clips to its own device rectangle so hostile text never touches a neighbour.
    cx.push_clip(rect);
    let safe = display_safe(raw, MAX_CELL_CHARS);
    let pad_left = CELL_PAD_X + extra_left;
    let inner_w = (rect.w - pad_left - CELL_PAD_X).max(0.0);
    draw_aligned_text(
        cx,
        Rect::new(rect.x + pad_left, rect.y, inner_w, rect.h),
        align,
        TextStyle::Body,
        &safe,
    );
    cx.pop_clip();
}

fn draw_aligned_text(
    cx: &mut PaintCx,
    inner: Rect,
    align: Align,
    style: TextStyle,
    safe_text: &str,
) {
    if inner.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, safe_text, pt, inner.w);
    if shown.is_empty() {
        return;
    }
    let line_w = layout_line(font, &shown, pt).width;
    let line_h = font.line_metrics(pt).height();
    let x = match align {
        Align::Left => inner.x,
        Align::Center => inner.x + (inner.w - line_w).max(0.0) * HALF,
        Align::Right => inner.x + (inner.w - line_w).max(0.0),
    };
    let y = inner.y + (inner.h - line_h).max(0.0) * HALF;
    cx.draw_text(&shown, Point::new(x, y), style, cx.theme().ink);
}

fn paint_empty_status(cx: &mut PaintCx, body_rect: Rect) {
    let pt = cx.theme().font_size(TextStyle::Body);
    let font = cx.fonts().for_style(TextStyle::Body);
    let line_w = layout_line(font, EMPTY_TABLE_STATUS, pt).width;
    let line_h = font.line_metrics(pt).height();
    let x = body_rect.x + (body_rect.w - line_w).max(0.0) * HALF;
    let y = body_rect.y + (body_rect.h - line_h).max(0.0) * HALF;
    cx.draw_text(
        EMPTY_TABLE_STATUS,
        Point::new(x, y),
        TextStyle::Body,
        cx.theme().muted_text,
    );
}
