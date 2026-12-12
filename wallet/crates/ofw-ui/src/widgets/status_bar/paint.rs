//! This module lays out and paints [`StatusBar`] backend health and signer presence items.

use ofw_font::{display_safe, ellipsize};
use ofw_raster::Color;

use super::{BackendStatus, SignerPresence, SignerStatusDot, StatusBar, MAX_TEXT_CHARS};
use crate::access::A11yValue;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::TextStyle;
use crate::widget::LayoutCx;
use crate::widgets::icons::{
    paint_check, paint_clock, paint_hollow_circle, paint_nostr_symbol, paint_warning_triangle,
};
use crate::widgets::sats::format_grouped_u64;

const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 6.0;
const ITEM_GAP_X: f32 = 14.0;
const ITEM_GAP_Y: f32 = 4.0;
const ICON_SIZE: f32 = 12.0;
const ICON_GAP: f32 = 5.0;

impl StatusBar {
    pub(super) fn backend_summary(&self) -> (String, A11yValue) {
        match &self.backend {
            BackendStatus::Connected { name, block_height } => {
                connected_summary(name, *block_height)
            }
            BackendStatus::Syncing {
                name,
                current_height,
                target_height,
            } => syncing_summary(name, *current_height, *target_height),
            BackendStatus::Offline { name } => {
                let text = format!("{} offline", safe_or(name, "Backend"));
                (text.clone(), A11yValue::Text(text))
            }
            BackendStatus::Failed { name, recovery } => failed_summary(name, recovery),
        }
    }

    pub(super) fn layout_status(&mut self, cx: &LayoutCx, max_w: f32, max_h: f32) -> Size {
        let inner_w = (max_w - PAD_X * 2.0).max(0.0);
        let row_h = non_neg(cx.line_height(TextStyle::Small)).max(ICON_SIZE);
        let mut cursor = WrapCursor::new(PAD_X, PAD_Y, inner_w, row_h);
        let (backend_text, _) = self.backend_summary();
        self.backend_rect = cursor.place(chip_width(cx, &backend_text, inner_w));
        self.signer_rects = self
            .signers
            .iter()
            .map(|dot| cursor.place(chip_width(cx, &signer_chip_text(dot), inner_w)))
            .collect();
        self.nostr_rect = if self.nostr_waiting > 0 {
            cursor.place(chip_width(cx, &self.nostr_text(), inner_w))
        } else {
            Rect::ZERO
        };
        let total_h = cursor.height() + PAD_Y;
        self.size = Size::new(max_w, total_h.min(max_h));
        self.size
    }

    pub(super) fn paint_status(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        cx.fill_rect(bounds, theme.surface);
        cx.fill_rect(Rect::new(0.0, 0.0, self.size.w, 1.0), theme.line);
        cx.push_clip(bounds);
        self.paint_backend(cx);
        for (dot, &rect) in self.signers.iter().zip(&self.signer_rects) {
            self.paint_signer(cx, dot, rect);
        }
        if self.nostr_waiting > 0 && !self.nostr_rect.is_empty() {
            let iy = self.nostr_rect.y + (self.nostr_rect.h - ICON_SIZE).max(0.0) * 0.5;
            let ib = Rect::new(self.nostr_rect.x, iy, ICON_SIZE, ICON_SIZE);
            paint_nostr_symbol(cx, ib, theme.wait);
            paint_chip_text(cx, self.nostr_rect, &self.nostr_text(), theme.ink);
        }
        cx.pop_clip();
    }

    fn paint_backend(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let (text, _) = self.backend_summary();
        let (icon_color, text_color) = match &self.backend {
            BackendStatus::Connected { .. } => (theme.ok, theme.ink),
            BackendStatus::Syncing { .. } => (theme.wait, theme.ink),
            BackendStatus::Offline { .. } => (theme.ink, theme.muted_text),
            BackendStatus::Failed { .. } => (theme.wait, theme.ink),
        };
        let iy = self.backend_rect.y + (self.backend_rect.h - ICON_SIZE).max(0.0) * 0.5;
        let ib = Rect::new(self.backend_rect.x, iy, ICON_SIZE, ICON_SIZE);
        match &self.backend {
            BackendStatus::Connected { .. } => paint_check(cx, ib, icon_color),
            BackendStatus::Syncing { .. } => paint_clock(cx, ib, icon_color),
            BackendStatus::Offline { .. } => paint_hollow_circle(cx, ib, icon_color),
            BackendStatus::Failed { .. } => paint_warning_triangle(cx, ib, icon_color),
        }
        paint_chip_text(cx, self.backend_rect, &text, text_color);
    }

    fn paint_signer(&self, cx: &mut PaintCx, dot: &SignerStatusDot, rect: Rect) {
        let theme = *cx.theme();
        let iy = rect.y + (rect.h - ICON_SIZE).max(0.0) * 0.5;
        let ib = Rect::new(rect.x, iy, ICON_SIZE, ICON_SIZE);
        match dot.presence {
            SignerPresence::Here => paint_check(cx, ib, theme.ok),
            SignerPresence::Waiting => paint_clock(cx, ib, theme.wait),
            SignerPresence::Offline => paint_hollow_circle(cx, ib, theme.ink),
        }
        paint_chip_text(cx, rect, &signer_chip_text(dot), theme.ink);
    }
}

struct WrapCursor {
    left: f32,
    x: f32,
    y: f32,
    max_w: f32,
    row_h: f32,
}

impl WrapCursor {
    fn new(left: f32, top: f32, max_w: f32, row_h: f32) -> WrapCursor {
        WrapCursor {
            left,
            x: left,
            y: top,
            max_w,
            row_h,
        }
    }

    fn place(&mut self, w: f32) -> Rect {
        if self.x > self.left && (self.x - self.left) + w > self.max_w {
            self.x = self.left;
            self.y += self.row_h + ITEM_GAP_Y;
        }
        let rect = Rect::new(self.x, self.y, w, self.row_h);
        self.x += w + ITEM_GAP_X;
        rect
    }

    fn height(&self) -> f32 {
        self.y + self.row_h
    }
}

fn signer_chip_text(dot: &SignerStatusDot) -> String {
    format!("S{} {}", dot.slot, dot.presence.word())
}

fn chip_width(cx: &LayoutCx, text: &str, max_w: f32) -> f32 {
    (ICON_SIZE + ICON_GAP + non_neg(cx.measure_line(text, TextStyle::Small).w)).min(max_w)
}

fn paint_chip_text(cx: &mut PaintCx, rect: Rect, text: &str, color: Color) {
    let tx = rect.x + ICON_SIZE + ICON_GAP;
    let max_w = (rect.right() - tx).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    let pt = cx.theme().font_size(TextStyle::Small);
    let shown = ellipsize(cx.fonts().for_style(TextStyle::Small), text, pt, max_w);
    let lh = cx
        .fonts()
        .for_style(TextStyle::Small)
        .line_metrics(pt)
        .height();
    let ty = rect.y + (rect.h - lh).max(0.0) * 0.5;
    cx.draw_text(&shown, Point::new(tx, ty), TextStyle::Small, color);
}

fn safe_or(raw: &str, fallback: &str) -> String {
    let safe = display_safe(raw, MAX_TEXT_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

fn connected_summary(name: &str, height: u64) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let h = format_grouped_u64(height);
    let text = format!("{s} connected, block {h}");
    let val = A11yValue::int(height.min(i64::MAX as u64) as i64, text.clone());
    (text, val)
}

fn syncing_summary(name: &str, cur: u64, target: u64) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let (c, t) = (format_grouped_u64(cur), format_grouped_u64(target));
    let text = format!("{s} syncing {c} of {t}");
    let val = A11yValue::int(cur.min(i64::MAX as u64) as i64, text.clone());
    (text, val)
}

fn failed_summary(name: &str, recovery: &str) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let r = display_safe(recovery, MAX_TEXT_CHARS);
    let text = if r.trim().is_empty() {
        format!("{s} failed")
    } else {
        format!("{s} failed. {r}")
    };
    (text.clone(), A11yValue::Text(text))
}
