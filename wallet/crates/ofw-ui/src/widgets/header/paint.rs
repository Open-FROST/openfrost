//! This module handles responsive multi-row placement and painting for [`Header`].

use ofw_font::ellipsize;
use ofw_raster::Color;

use super::Header;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;
use crate::widgets::icons::paint_warning_triangle;

const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 10.0;
const GAP: f32 = 12.0;
const ROW_GAP: f32 = 6.0;
const BADGE_PAD_X: f32 = 8.0;
const BADGE_PAD_Y: f32 = 3.0;
const ICON_SIZE: f32 = 12.0;
const ICON_GAP: f32 = 5.0;

impl Header {
    pub(super) fn badge_size(&self, cx: &LayoutCx) -> Size {
        if !self.show_network_badge() {
            return Size::ZERO;
        }
        let text = cx.measure_line(self.network.label(), TextStyle::Small);
        let icon = if self.network.is_test_network() {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        };
        Size::new(
            non_neg(text.w) + icon + BADGE_PAD_X * 2.0,
            non_neg(text.h).max(ICON_SIZE) + BADGE_PAD_Y * 2.0,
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
        let meta_w = thresh.w + opt_gap(badge.w);
        if meta_w <= inner_w {
            let h = thresh.h.max(badge.h);
            self.threshold_rect = center_y_rect(PAD_X, y, h, thresh);
            self.badge_rect = opt_center_rect(self.threshold_rect.right() + GAP, y, h, badge);
            return y + h;
        }
        let t_sz = Size::new(thresh.w.min(inner_w), thresh.h);
        self.threshold_rect = Rect::new(PAD_X, y, t_sz.w, t_sz.h);
        if badge.w <= 0.0 {
            self.badge_rect = Rect::ZERO;
            return self.threshold_rect.bottom();
        }
        let by = self.threshold_rect.bottom() + ROW_GAP;
        self.badge_rect = Rect::new(PAD_X, by, badge.w.min(inner_w), badge.h);
        self.badge_rect.bottom()
    }

    fn place_right_wrapped(&mut self, y: f32, inner_w: f32, right: [Size; 2]) -> f32 {
        let right_w = right[0].w + opt_gap(right[1].w);
        if right_w <= inner_w {
            let h = right[0].h.max(right[1].h);
            self.balance_rect = center_y_rect(PAD_X, y, h, right[0]);
            self.action_rect = opt_center_rect(self.balance_rect.right() + GAP, y, h, right[1]);
            return y + h;
        }
        self.balance_rect = Rect::new(PAD_X, y, right[0].w.min(inner_w), right[0].h);
        if right[1].w <= 0.0 {
            self.action_rect = Rect::ZERO;
            return self.balance_rect.bottom();
        }
        let ay = self.balance_rect.bottom() + ROW_GAP;
        self.action_rect = Rect::new(PAD_X, ay, right[1].w.min(inner_w), right[1].h);
        self.action_rect.bottom()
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
        let (thresh, bal) = (self.threshold_text(), self.balance_text());
        paint_text(
            cx,
            self.title_rect,
            &self.wallet_name,
            TextStyle::Big,
            theme.ink,
        );
        paint_text(
            cx,
            self.threshold_rect,
            &thresh,
            TextStyle::Small,
            theme.muted_text,
        );
        self.paint_badge(cx);
        paint_text(cx, self.balance_rect, &bal, TextStyle::Mono, theme.ink);
        if let Some(action) = &self.action {
            cx.paint_child(self.action_rect, action.as_ref());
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
        draw_badge_label(cx, x, self.badge_rect, self.network.label(), color);
    }
}

fn draw_badge_label(cx: &mut PaintCx, x: f32, rect: Rect, text: &str, color: Color) {
    let max_w = (rect.right() - BADGE_PAD_X - x).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    let pt = cx.theme().font_size(TextStyle::Small);
    let font = cx.fonts().for_style(TextStyle::Small);
    let shown = ellipsize(font, text, pt, max_w);
    let lh = font.line_metrics(pt).height();
    let ty = rect.y + (rect.h - lh).max(0.0) * 0.5;
    cx.draw_text(&shown, Point::new(x, ty), TextStyle::Small, color);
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
    let shown = ellipsize(cx.fonts().for_style(style), text, pt, rect.w);
    if shown.is_empty() {
        return;
    }
    cx.push_clip(rect);
    cx.draw_text(&shown, rect.origin(), style, color);
    cx.pop_clip();
}
