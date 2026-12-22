//! This module handles responsive multi-row placement and painting for [`Header`].

use ofw_font::{layout_line, wrap};
use ofw_raster::Color;

use super::Header;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;
use crate::widgets::icons::paint_warning_triangle;
use crate::widgets::whole::{amount_lines, draw_amount_lines};

const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 10.0;
const GAP: f32 = 12.0;
const ROW_GAP: f32 = 6.0;
const BADGE_PAD_X: f32 = 8.0;
const BADGE_PAD_Y: f32 = 3.0;
const ICON_SIZE: f32 = 12.0;
const ICON_GAP: f32 = 5.0;

impl Header {
    pub(super) fn measure_threshold(&mut self, cx: &LayoutCx, inner_w: f32) -> Size {
        let text = self.threshold_text();
        let (lines, sz) = wrap_measured(cx, &text, TextStyle::Small, inner_w);
        self.threshold_lines = lines;
        sz
    }

    /// `measure_balance` wraps the balance only at spaces, so its digits stay on one line, and
    /// shows a note in place of digits that no line can hold.
    pub(super) fn measure_balance(&mut self, cx: &LayoutCx, inner_w: f32) -> Size {
        let (style, text) = (TextStyle::Mono, self.balance_text());
        let (pt, font) = (cx.theme().font_size(style), cx.fonts().for_style(style));
        let lines = amount_lines(font, &text, pt, inner_w);
        let sz = lines_size(cx, &lines, style, inner_w);
        self.balance_lines = lines;
        sz
    }

    pub(super) fn measure_badge(&mut self, cx: &LayoutCx, inner_w: f32) -> Size {
        if !self.show_network_badge() {
            self.badge_lines.clear();
            return Size::ZERO;
        }
        let icon = if self.network.is_test_network() {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        };
        let avail = (inner_w - icon - BADGE_PAD_X * 2.0).max(1.0);
        let (lines, sz) = wrap_measured(cx, self.network.label(), TextStyle::Small, avail);
        self.badge_lines = lines;
        Size::new(
            (sz.w + icon + BADGE_PAD_X * 2.0).min(inner_w.max(0.0)),
            sz.h.max(ICON_SIZE) + BADGE_PAD_Y * 2.0,
        )
    }

    pub(super) fn place_rows(&mut self, max_w: f32, left: [Size; 3], right: [Size; 2]) -> f32 {
        let inner_w = (max_w - PAD_X * 2.0).max(0.0);
        let left_w = left[0].w + GAP + left[1].w + opt_gap(left[2].w);
        let right_w = right[0].w + opt_gap(right[1].w);
        if left_w + GAP + right_w <= inner_w {
            return self.place_single_row(max_w, inner_w, right_w, left, right);
        }
        let y_after_left = self.place_left_wrapped(inner_w, left);
        let y_after_right = self.place_right_wrapped(y_after_left + ROW_GAP, inner_w, right);
        y_after_right + PAD_Y
    }

    fn place_single_row(
        &mut self,
        max_w: f32,
        inner_w: f32,
        right_w: f32,
        left: [Size; 3],
        right: [Size; 2],
    ) -> f32 {
        let h = left
            .iter()
            .chain(&right)
            .map(|s| s.h)
            .fold(0.0_f32, f32::max);
        let mut x = PAD_X;
        self.title_rect = center_y_rect(x, PAD_Y, h, Size::new(left[0].w.min(inner_w), left[0].h));
        x += self.title_rect.w + GAP;
        self.threshold_rect = center_y_rect(x, PAD_Y, h, left[1]);
        x += self.threshold_rect.w + GAP;
        self.badge_rect = opt_center_rect(x, PAD_Y, h, left[2]);
        let rx = (max_w - PAD_X - right_w).max(PAD_X);
        self.balance_rect = center_y_rect(rx, PAD_Y, h, right[0]);
        self.action_rect = opt_center_rect(self.balance_rect.right() + GAP, PAD_Y, h, right[1]);
        PAD_Y + h + PAD_Y
    }

    fn place_left_wrapped(&mut self, inner_w: f32, left: [Size; 3]) -> f32 {
        let meta_w = left[1].w + opt_gap(left[2].w);
        if left[0].w + GAP + meta_w <= inner_w {
            let h = left.iter().map(|s| s.h).fold(0.0_f32, f32::max);
            self.title_rect = center_y_rect(PAD_X, PAD_Y, h, left[0]);
            let tx = self.title_rect.right() + GAP;
            self.threshold_rect = center_y_rect(tx, PAD_Y, h, left[1]);
            self.badge_rect = opt_center_rect(self.threshold_rect.right() + GAP, PAD_Y, h, left[2]);
            return PAD_Y + h;
        }
        let title_sz = Size::new(left[0].w.min(inner_w), left[0].h);
        self.title_rect = Rect::new(PAD_X, PAD_Y, title_sz.w, title_sz.h);
        let y = self.title_rect.bottom() + ROW_GAP;
        self.place_meta_wrapped(y, inner_w, left[1], left[2])
    }

    fn place_meta_wrapped(&mut self, y: f32, inner_w: f32, thresh: Size, badge: Size) -> f32 {
        let (a, b, bottom) = place_pair(y, inner_w, thresh, badge);
        self.threshold_rect = a;
        self.badge_rect = b;
        bottom
    }

    fn place_right_wrapped(&mut self, y: f32, inner_w: f32, right: [Size; 2]) -> f32 {
        let (a, b, bottom) = place_pair(y, inner_w, right[0], right[1]);
        self.balance_rect = a;
        self.action_rect = b;
        bottom
    }

    pub(super) fn paint_header(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let full = Rect::from_origin_size(Point::ZERO, self.size);
        cx.fill_rect(full, theme.surface);
        let line_y = (self.size.h - 1.0).max(0.0);
        cx.fill_rect(Rect::new(0.0, line_y, self.size.w, 1.0), theme.line);
        cx.push_clip(full);
        self.paint_header_items(cx, theme);
        cx.pop_clip();
    }

    fn paint_header_items(&self, cx: &mut PaintCx, theme: crate::theme::Theme) {
        paint_text(
            cx,
            self.title_rect,
            &self.wallet_name,
            TextStyle::Big,
            theme.ink,
        );
        paint_lines(
            cx,
            self.threshold_rect,
            &self.threshold_lines,
            TextStyle::Small,
            theme.muted_text,
        );
        self.paint_badge(cx);
        let at = self.balance_rect.origin();
        let _ = draw_amount_lines(cx, at, &self.balance_lines, TextStyle::Mono, theme.ink);
        if self.action_visible() {
            if let Some(action) = &self.action {
                cx.paint_child(self.action_rect, action.as_ref());
            }
        }
    }

    fn paint_badge(&self, cx: &mut PaintCx) {
        if !self.show_network_badge() || self.badge_rect.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let test = self.network.is_test_network();
        let color = if test { theme.wait } else { theme.ink };
        cx.fill_rounded_rect(self.badge_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(self.badge_rect, 1.0, color);
        let mut x = self.badge_rect.x + BADGE_PAD_X;
        if test {
            let iy = self.badge_rect.y + (self.badge_rect.h - ICON_SIZE).max(0.0) * 0.5;
            paint_warning_triangle(cx, Rect::new(x, iy, ICON_SIZE, ICON_SIZE), color);
            x += ICON_SIZE + ICON_GAP;
        }
        let text_w = (self.badge_rect.right() - BADGE_PAD_X - x).max(0.0);
        let text_rect = Rect::new(
            x,
            self.badge_rect.y + BADGE_PAD_Y,
            text_w,
            (self.badge_rect.h - BADGE_PAD_Y * 2.0).max(0.0),
        );
        paint_lines(cx, text_rect, &self.badge_lines, TextStyle::Small, color);
    }
}

fn wrap_measured(cx: &LayoutCx, text: &str, style: TextStyle, max_w: f32) -> (Vec<String>, Size) {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let limit = max_w.max(1.0);
    let mut lines = Vec::new();
    for line in wrap(font, text, pt, limit) {
        if layout_line(font, &line, pt).width <= limit {
            lines.push(line);
        } else {
            split_chars(font, &line, pt, limit, &mut lines);
        }
    }
    let sz = lines_size(cx, &lines, style, max_w);
    (lines, sz)
}

fn lines_size(cx: &LayoutCx, lines: &[String], style: TextStyle, max_w: f32) -> Size {
    let (pt, font) = (cx.theme().font_size(style), cx.fonts().for_style(style));
    let widest = lines
        .iter()
        .map(|l| non_neg(layout_line(font, l, pt).width))
        .fold(0.0_f32, f32::max);
    let h = lines.len().max(1) as f32 * non_neg(cx.line_height(style));
    Size::new(widest.min(max_w.max(1.0)), h)
}

fn split_chars(font: &ofw_font::Font, line: &str, pt: f32, limit: f32, out: &mut Vec<String>) {
    let mut cur = String::new();
    for ch in line.chars() {
        let mut cand = cur.clone();
        cand.push(ch);
        if !cur.is_empty() && layout_line(font, &cand, pt).width > limit {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
}

fn paint_lines(cx: &mut PaintCx, rect: Rect, lines: &[String], style: TextStyle, color: Color) {
    if rect.is_empty() || lines.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let lh = cx.fonts().for_style(style).line_metrics(pt).height();
    let total_h = lines.len() as f32 * lh;
    let y0 = rect.y + (rect.h - total_h).max(0.0) * 0.5;
    cx.push_clip(rect);
    for (i, line) in lines.iter().enumerate() {
        if !line.is_empty() {
            cx.draw_text(line, Point::new(rect.x, y0 + i as f32 * lh), style, color);
        }
    }
    cx.pop_clip();
}

fn place_pair(y: f32, inner_w: f32, first: Size, second: Size) -> (Rect, Rect, f32) {
    if first.w + opt_gap(second.w) <= inner_w {
        let h = first.h.max(second.h);
        let a = center_y_rect(PAD_X, y, h, first);
        let b = opt_center_rect(a.right() + GAP, y, h, second);
        return (a, b, y + h);
    }
    let a = Rect::new(PAD_X, y, first.w.min(inner_w), first.h);
    if second.w <= 0.0 {
        return (a, Rect::ZERO, a.bottom());
    }
    let by = a.bottom() + ROW_GAP;
    let b = Rect::new(PAD_X, by, second.w.min(inner_w), second.h);
    (a, b, b.bottom())
}

fn opt_gap(w: f32) -> f32 {
    if w > 0.0 {
        GAP + w
    } else {
        0.0
    }
}

fn opt_center_rect(x: f32, row_y: f32, row_h: f32, sz: Size) -> Rect {
    if sz.w > 0.0 {
        center_y_rect(x, row_y, row_h, sz)
    } else {
        Rect::ZERO
    }
}

fn center_y_rect(x: f32, row_y: f32, row_h: f32, sz: Size) -> Rect {
    let y = row_y + (row_h - sz.h).max(0.0) * 0.5;
    Rect::new(x, y, non_neg(sz.w), non_neg(sz.h))
}

fn paint_text(cx: &mut PaintCx, rect: Rect, text: &str, style: TextStyle, color: Color) {
    if rect.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let shown = crate::fonts::ellipsize(cx.fonts().for_style(style), text, pt, rect.w);
    if shown.is_empty() {
        return;
    }
    cx.push_clip(rect);
    cx.draw_text(&shown, rect.origin(), style, color);
    cx.pop_clip();
}
