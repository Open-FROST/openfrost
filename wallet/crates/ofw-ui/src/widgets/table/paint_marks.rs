//! This module paints focus marks, check marks, sort arrows and aligned text for [`super::Table`].

use ofw_font::layout_line;

use super::Align;
use crate::access::SortDirection;
use crate::fonts::ellipsize;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH};

pub(super) const CELL_PAD_X: f32 = 8.0;
pub(super) const HALF: f32 = 0.5;
const ARROW_STEPS: usize = 5;
const ARROW_STEP_WIDTH: f32 = 2.0;
const ARROW_STEP_HEIGHT: f32 = 1.0;
const ARROW_BASE_WIDTH: f32 = 1.0;
const CHECK_MARGIN_X: f32 = 5.0;
const CHECK_STROKE: f32 = 2.0;
const CHECK_HEIGHT: f32 = 7.0;
const CHECK_POINTS: [(f32, f32); 7] = [
    (0.0, 3.0),
    (1.0, 4.0),
    (2.0, 5.0),
    (3.0, 4.0),
    (4.0, 3.0),
    (5.0, 2.0),
    (6.0, 1.0),
];

pub(super) fn paint_focus_mark(cx: &mut PaintCx, rect: Rect) {
    let (outer, sep) = cx.theme().focus_colors(FocusRingStyle::Default);
    cx.stroke_rect(rect, FOCUS_RING_WIDTH, outer);
    let inner = rect.inset(FOCUS_RING_WIDTH);
    if !inner.is_empty() {
        cx.stroke_rect(inner, FOCUS_SEPARATION_WIDTH, sep);
    }
}

pub(super) fn paint_check_mark(cx: &mut PaintCx, row_rect: Rect) {
    let x0 = row_rect.x + CHECK_MARGIN_X;
    let y0 = row_rect.y + (row_rect.h - CHECK_HEIGHT).max(0.0) * HALF;
    let ink = cx.theme().ink;
    for (dx, dy) in CHECK_POINTS {
        let stroke = Rect::new(x0 + dx, y0 + dy, CHECK_STROKE, CHECK_STROKE);
        cx.fill_rect(stroke, ink);
    }
}

pub(super) fn paint_sort_arrow(cx: &mut PaintCx, header_rect: Rect, dir: SortDirection) {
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

pub(super) fn draw_aligned_text(
    cx: &mut PaintCx,
    inner: Rect,
    align: Align,
    style: TextStyle,
    safe_text: &str,
    ink: ofw_raster::Color,
    whole: bool,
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
    if !whole || cx.shows_whole(Rect::new(x, y, line_w, line_h)) {
        cx.draw_text(&shown, Point::new(x, y), style, ink);
    }
}

pub(super) fn confirmation(cx: &mut PaintCx, cell: Rect, count: Option<u32>) -> f32 {
    let Some(n) = count else { return 0.0 };
    const SIDE: f32 = 12.0;
    const GAP: f32 = 4.0;
    let side = SIDE * cx.theme().text_scale;
    let rect = Rect::new(
        cell.x + CELL_PAD_X,
        cell.y + (cell.h - side) * HALF,
        side,
        side,
    );
    if cell.w >= side + CELL_PAD_X * 2.0 && cx.shows_whole(rect) {
        if n == 0 {
            crate::widgets::icons::paint_clock(cx, rect, cx.theme().wait);
        } else {
            crate::widgets::icons::paint_check(cx, rect, cx.theme().ok);
        }
    }
    side + GAP
}

pub(super) fn cell_ink(
    cx: &mut PaintCx,
    rect: Rect,
    extra: f32,
    selected: bool,
    warning: bool,
) -> ofw_raster::Color {
    if !warning {
        return cx.theme().ink;
    }
    if selected {
        // Amber needs a light surface to keep text contrast on a glacier row.
        const INSET: f32 = 4.0;
        let mut background = rect.inset(INSET);
        background.x += extra;
        background.w -= extra;
        if !background.is_empty() {
            cx.fill_rect(background, cx.theme().surface);
        }
    }
    cx.theme().wait
}

// The focus mark is drawn last. Include its separation stroke in the clip
// used to decide whether an exact amount fits.
pub(super) fn clip_content(cx: &mut PaintCx, row: Rect, focused: bool, selected: bool) {
    let margin = if focused {
        FOCUS_RING_WIDTH + FOCUS_SEPARATION_WIDTH
    } else if selected {
        super::paint::SELECTION_BORDER_WIDTH
    } else {
        0.
    };
    cx.push_clip(row.inset(margin));
}
