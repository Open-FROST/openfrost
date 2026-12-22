//! This module paints the sticky header row, sort indicator and virtualized body rows of [`Table`].

use crate::access_escape::paint_label;
use ofw_font::layout_line;

use super::paint_marks::{
    cell_ink, draw_aligned_text, paint_check_mark, paint_focus_mark, paint_sort_arrow, CELL_PAD_X,
    HALF,
};
use super::{Align, Column, Table};
use crate::access::SortDirection;
use crate::fonts::ellipsize;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle};

pub(super) const MAX_CELL_CHARS: usize = 512;
const DIVIDER_WIDTH: f32 = 1.0;
pub(super) const SELECTION_BORDER_WIDTH: f32 = 2.0;
const ARROW_RESERVE: f32 = 14.0;
const CHECK_TEXT_RESERVE: f32 = 10.0;
const CLIPPED_HEADER_MARK_WIDTH: f32 = 6.0;

impl Table {
    pub(super) fn paint_table(&self, cx: &mut PaintCx) {
        let _ = self.reconcile_model();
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
        let focused = cx.is_focused(self.header_row_id);
        cx.push_clip(header_rect);
        cx.fill_rect(header_rect, cx.theme().surface_alt);
        let focus_mark = self.paint_header_cells(cx, header_rect, focused);
        let line_y = (header_h - DIVIDER_WIDTH).max(0.0);
        cx.fill_rect(
            Rect::new(0.0, line_y, self.size.w, DIVIDER_WIDTH),
            cx.theme().line,
        );
        if focused {
            let mark = focus_mark.unwrap_or_else(|| right_edge_focus_rect(header_rect));
            paint_focus_mark(cx, mark);
            cx.record_focus_rect(Rect::ZERO, FocusRingStyle::Default);
        }
        cx.pop_clip();
    }

    fn paint_header_cells(
        &self,
        cx: &mut PaintCx,
        header_rect: Rect,
        header_focused: bool,
    ) -> Option<Rect> {
        let active =
            (!self.columns.is_empty()).then(|| self.active_header.min(self.columns.len() - 1));
        let mut x = 0.0_f64;
        let mut focus_mark = None;
        for (idx, col) in self.columns.iter().enumerate() {
            let cell = Rect::new(self.column_x(x), 0.0, col.width, header_rect.h);
            let sort = self.sort.and_then(|(sc, dir)| (sc == idx).then_some(dir));
            paint_header_cell(cx, cell, col, sort);
            if header_focused && active == Some(idx) {
                focus_mark = Some(header_focus_mark_rect(cell, header_rect));
            }
            x += f64::from(col.width);
        }
        focus_mark
    }

    fn paint_body(&self, cx: &mut PaintCx) {
        let body_rect = Rect::new(0.0, self.header_height, self.size.w, self.body_height());
        if body_rect.is_empty() {
            return;
        }
        let body_focused = cx.is_focused(self.id);
        let active_row = self.resolved_active_row();
        cx.push_clip(body_rect);
        let mut painted_focus = false;
        if let Some(status) = self.active_status() {
            paint_status(cx, body_rect, status);
        } else {
            for row in self.visible_row_range() {
                let row_focused = body_focused && active_row == Some(row);
                self.paint_row(cx, row, body_rect, row_focused);
                painted_focus |= row_focused;
            }
        }
        if body_focused {
            if !painted_focus {
                paint_focus_mark(cx, body_rect);
            }
            // The table draws its own inset focus mark so sticky headers never cover the mark.
            cx.record_focus_rect(Rect::ZERO, FocusRingStyle::Default);
        }
        cx.pop_clip();
    }

    fn paint_row(&self, cx: &mut PaintCx, row: usize, body_rect: Rect, focused: bool) {
        let row_y = self.row_local_y(row);
        let row_rect = Rect::new(0.0, row_y, self.size.w, self.row_height);
        let selected = self.is_row_selected(row);
        paint_row_background(cx, row_rect, row, selected);
        if selected && self.horizontal.offset == 0.0 {
            self.paint_row_check_mark(cx, row_rect);
        }
        super::paint_marks::clip_content(cx, row_rect, focused, selected);
        self.paint_row_cells(cx, row, row_y, body_rect, selected);
        cx.pop_clip();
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
                let raw = self.model.display_cell(row, col_idx);
                let extra_left = f32::from(selected && col_idx == 0) * CHECK_TEXT_RESERVE;
                let count = self.model.confirmations(row, col_idx);
                let extra_left =
                    extra_left + super::paint_marks::confirmation(cx, cell_rect, count);
                let integer = count.is_some() || self.model.cell_integer(row, col_idx).is_some();
                let warning = self.model.cell_warning(row, col_idx).is_some();
                let ink = cell_ink(cx, cell_rect, extra_left, selected, warning);
                paint_body_cell(cx, cell_rect, col.align, extra_left, &raw, integer, ink);
            }
            x += f64::from(col.width);
        }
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

fn header_focus_mark_rect(cell: Rect, header_rect: Rect) -> Rect {
    if cell.x >= header_rect.x && cell.right() <= header_rect.right() {
        return cell;
    }
    match cell.intersect(header_rect) {
        Some(visible) if visible.w >= CLIPPED_HEADER_MARK_WIDTH => visible,
        _ if cell.x < header_rect.x => Rect::new(
            header_rect.x,
            header_rect.y,
            CLIPPED_HEADER_MARK_WIDTH.min(header_rect.w),
            header_rect.h,
        ),
        _ => right_edge_focus_rect(header_rect),
    }
}

fn right_edge_focus_rect(header_rect: Rect) -> Rect {
    let w = CLIPPED_HEADER_MARK_WIDTH.min(header_rect.w);
    Rect::new(header_rect.right() - w, header_rect.y, w, header_rect.h)
}

fn paint_header_cell(cx: &mut PaintCx, rect: Rect, col: &Column, sort: Option<SortDirection>) {
    if rect.is_empty() {
        return;
    }
    cx.push_clip(rect);
    let reserve = if sort.is_some() { ARROW_RESERVE } else { 0.0 };
    let text_w = (rect.w - CELL_PAD_X * 2.0 - reserve).max(0.0);
    let inner = Rect::new(rect.x + CELL_PAD_X, rect.y, text_w, rect.h);
    let safe = paint_label(&col.title, MAX_CELL_CHARS);
    draw_aligned_text(
        cx,
        inner,
        col.align,
        TextStyle::Strong,
        &safe,
        cx.theme().ink,
        false,
    );
    if let Some(dir) = sort {
        paint_sort_arrow(cx, rect, dir);
    }
    let divider_x = (rect.right() - DIVIDER_WIDTH).max(rect.x);
    let divider = Rect::new(divider_x, rect.y, DIVIDER_WIDTH, rect.h);
    cx.fill_rect(divider, cx.theme().line);
    cx.pop_clip();
}

fn paint_body_cell(
    cx: &mut PaintCx,
    rect: Rect,
    align: Align,
    extra_left: f32,
    raw: &str,
    integer: bool,
    ink: ofw_raster::Color,
) {
    if rect.is_empty() {
        return;
    }
    // Every cell clips to its own device rectangle so hostile text never touches a neighbour.
    cx.push_clip(rect);
    let safe = paint_label(raw, MAX_CELL_CHARS);
    let pad_left = CELL_PAD_X + extra_left;
    let inner_w = (rect.w - pad_left - CELL_PAD_X).max(0.0);
    let text = cell_text(cx, raw, &safe, integer, inner_w);
    draw_aligned_text(
        cx,
        Rect::new(rect.x + pad_left, rect.y, inner_w, rect.h),
        align,
        TextStyle::Body,
        text,
        ink,
        integer,
    );
    cx.pop_clip();
}

fn cell_text<'a>(cx: &PaintCx, raw: &str, safe: &'a str, integer: bool, width: f32) -> &'a str {
    if !integer {
        return safe;
    }
    let pt = cx.theme().font_size(TextStyle::Body);
    let font = cx.fonts().for_style(TextStyle::Body);
    if raw.chars().nth(MAX_CELL_CHARS).is_some() || layout_line(font, safe, pt).width > width {
        "…"
    } else {
        safe
    }
}

fn paint_status(cx: &mut PaintCx, body_rect: Rect, status: &str) {
    let inner_w = (body_rect.w - CELL_PAD_X * 2.0).max(0.0);
    if inner_w <= 0.0 || body_rect.h <= 0.0 {
        return;
    }
    let safe = paint_label(status, MAX_CELL_CHARS);
    let pt = cx.theme().font_size(TextStyle::Body);
    let font = cx.fonts().for_style(TextStyle::Body);
    let shown = ellipsize(font, &safe, pt, inner_w);
    if shown.is_empty() {
        return;
    }
    let line_w = layout_line(font, &shown, pt).width;
    let line_h = font.line_metrics(pt).height();
    let x = body_rect.x + CELL_PAD_X + (inner_w - line_w).max(0.0) * HALF;
    let y = body_rect.y + (body_rect.h - line_h).max(0.0) * HALF;
    cx.draw_text(
        &shown,
        Point::new(x, y),
        TextStyle::Body,
        cx.theme().muted_text,
    );
}

#[test]
fn offscreen_header_mark_follows_the_active_side() {
    let viewport = Rect::new(0.0, 0.0, 300.0, 40.0);
    let mark = |x| header_focus_mark_rect(Rect::new(x, 0.0, 100.0, 40.0), viewport);
    assert_eq!(mark(-110.0).x, viewport.x);
    assert_eq!(mark(350.0).right(), viewport.right());
}
