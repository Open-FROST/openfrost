//! This module handles layout placement and painting for [`Header`].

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
        let single = left_w + GAP + right_w <= inner_w;
        let row1_h = left.iter().map(|s| s.h).fold(0.0_f32, f32::max);
        let row2_h = right.iter().map(|s| s.h).fold(0.0_f32, f32::max);
        let top_h = if single { row1_h.max(row2_h) } else { row1_h };
        self.place_left(inner_w, top_h, left);
        let (ry, rh) = if single {
            (PAD_Y, top_h)
        } else {
            (PAD_Y + top_h + ROW_GAP, row2_h)
        };
        let rx = if single {
            (max_w - PAD_X - right_w).max(PAD_X)
        } else {
            PAD_X
        };
        self.place_right(rx, ry, rh, inner_w, right);
        ry + rh + PAD_Y
    }

    fn place_left(&mut self, inner_w: f32, top_h: f32, left: [Size; 3]) {
        let mut x = PAD_X;
        let title_sz = Size::new(left[0].w.min(inner_w), left[0].h);
        self.title_rect = center_y_rect(x, PAD_Y, top_h, title_sz);
        x += self.title_rect.w + GAP;
        self.threshold_rect = center_y_rect(x, PAD_Y, top_h, left[1]);
        x += self.threshold_rect.w + GAP;
        self.badge_rect = if left[2].w > 0.0 {
            center_y_rect(x, PAD_Y, top_h, left[2])
        } else {
            Rect::ZERO
        };
    }

    fn place_right(&mut self, rx: f32, ry: f32, rh: f32, inner_w: f32, right: [Size; 2]) {
        let bal_sz = Size::new(right[0].w.min(inner_w), right[0].h);
        self.balance_rect = center_y_rect(rx, ry, rh, bal_sz);
        let ax = self.balance_rect.right() + GAP;
        self.action_rect = if right[1].w > 0.0 {
            center_y_rect(ax, ry, rh, right[1])
        } else {
            Rect::ZERO
        };
    }

    pub(super) fn paint_header(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        cx.fill_rect(bounds, theme.surface);
        let line_y = (self.size.h - 1.0).max(0.0);
        cx.fill_rect(Rect::new(0.0, line_y, self.size.w, 1.0), theme.line);
        paint_text(
            cx,
            self.title_rect,
            &self.wallet_name,
            TextStyle::Big,
            theme.ink,
        );
        let thresh = self.threshold_text();
        paint_text(
            cx,
            self.threshold_rect,
            &thresh,
            TextStyle::Small,
            theme.muted_text,
        );
        self.paint_badge(cx);
        let bal = self.balance_text();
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
        let color = if self.network.is_test_network() {
            theme.wait
        } else {
            theme.ink
        };
        cx.fill_rounded_rect(self.badge_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(self.badge_rect, 1.0, color);
        let mut x = self.badge_rect.x + BADGE_PAD_X;
        if self.network.is_test_network() {
            let iy = self.badge_rect.y + (self.badge_rect.h - ICON_SIZE).max(0.0) * 0.5;
            paint_warning_triangle(cx, Rect::new(x, iy, ICON_SIZE, ICON_SIZE), color);
            x += ICON_SIZE + ICON_GAP;
        }
        let pt = theme.font_size(TextStyle::Small);
        let lh = cx
            .fonts()
            .for_style(TextStyle::Small)
            .line_metrics(pt)
            .height();
        let ty = self.badge_rect.y + (self.badge_rect.h - lh).max(0.0) * 0.5;
        cx.draw_text(
            self.network.label(),
            Point::new(x, ty),
            TextStyle::Small,
            color,
        );
    }
}

fn opt_gap(w: f32) -> f32 {
    if w > 0.0 {
        GAP + w
    } else {
        0.0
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
