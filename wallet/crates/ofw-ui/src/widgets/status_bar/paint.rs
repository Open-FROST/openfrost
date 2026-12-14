//! This module lays out and paints [`StatusBar`] backend health and signer presence items.

use ofw_font::{ellipsize, layout_line, wrap};
use ofw_raster::Color;

use super::{BackendStatus, SignerPresence, SignerStatusDot, StatusBar};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::TextStyle;
use crate::widget::LayoutCx;
use crate::widgets::icons::{
    paint_check, paint_clock, paint_hollow_circle, paint_nostr_symbol, paint_warning_triangle,
};

const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 6.0;
const ITEM_GAP_X: f32 = 14.0;
const ITEM_GAP_Y: f32 = 4.0;
const ICON_SIZE: f32 = 12.0;
const ICON_GAP: f32 = 5.0;
/// `FIT_SLACK` keeps the name and the state's first word on one line despite kerning and rounding.
const FIT_SLACK: f32 = 0.5;

impl StatusBar {
    pub(super) fn layout_status(&mut self, cx: &LayoutCx, max_w: f32, max_h: f32) -> Size {
        let inner_w = (max_w - PAD_X * 2.0).max(0.0);
        let line_h = non_neg(cx.line_height(TextStyle::Small));
        let row_h = line_h.max(ICON_SIZE);
        let mut cursor = self.layout_backend_block(cx, Size::new(inner_w, max_h), line_h, row_h);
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
        let total_h = cursor.height().max(self.backend_rect.bottom()) + PAD_Y;
        self.size = Size::new(max_w, total_h.min(max_h));
        self.size
    }

    /// `layout_backend_block` wraps the backend summary across lines. When the bar is too short
    /// for every line, the name gives way so the state still starts on the first line.
    fn layout_backend_block(
        &mut self,
        cx: &LayoutCx,
        room: Size,
        line_h: f32,
        row_h: f32,
    ) -> WrapCursor {
        let (name, state) = self.backend_parts();
        let inner_w = room.w;
        let mut cursor = WrapCursor::new(PAD_X, PAD_Y, inner_w, row_h);
        let text_w = (inner_w - ICON_SIZE - ICON_GAP).max(1.0);
        self.backend_lines = wrap_backend_text(cx, &format!("{name} {state}"), text_w);
        if PAD_Y * 2.0 + self.backend_lines.len() as f32 * line_h > room.h {
            self.backend_lines = state_first_lines(cx, &name, &state, text_w);
        }
        if self.backend_lines.len() > 1 {
            let bh = (self.backend_lines.len() as f32 * line_h).max(row_h);
            self.backend_rect = Rect::new(PAD_X, PAD_Y, inner_w, bh);
            let next_y = self.backend_rect.bottom() + ITEM_GAP_Y;
            return WrapCursor::new(PAD_X, next_y, inner_w, row_h);
        }
        let line = self.backend_lines.first().map_or("", String::as_str);
        self.backend_rect = cursor.place(chip_width(cx, line, inner_w));
        cursor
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
        let (icon_color, text_color) = match &self.backend {
            BackendStatus::Connected { .. } => (theme.ok, theme.ink),
            BackendStatus::Syncing { .. } | BackendStatus::Failed { .. } => (theme.wait, theme.ink),
            BackendStatus::Offline { .. } => (theme.ink, theme.muted_text),
        };
        let row_h = if self.backend_lines.len() > 1 {
            small_line_h(cx).max(ICON_SIZE)
        } else {
            self.backend_rect.h
        };
        let iy = self.backend_rect.y + (row_h - ICON_SIZE).max(0.0) * 0.5;
        paint_backend_icon(
            cx,
            &self.backend,
            Rect::new(self.backend_rect.x, iy, ICON_SIZE, ICON_SIZE),
            icon_color,
        );
        if self.backend_lines.len() > 1 {
            paint_wrapped_lines(cx, self.backend_rect, &self.backend_lines, text_color);
        } else if let Some(line) = self.backend_lines.first() {
            paint_chip_text(cx, self.backend_rect, line, text_color);
        }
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

fn paint_backend_icon(cx: &mut PaintCx, status: &BackendStatus, rect: Rect, color: Color) {
    match status {
        BackendStatus::Connected { .. } => paint_check(cx, rect, color),
        BackendStatus::Syncing { .. } => paint_clock(cx, rect, color),
        BackendStatus::Offline { .. } => paint_hollow_circle(cx, rect, color),
        BackendStatus::Failed { .. } => paint_warning_triangle(cx, rect, color),
    }
}

fn small_line_h(cx: &PaintCx) -> f32 {
    let pt = cx.theme().font_size(TextStyle::Small);
    cx.fonts()
        .for_style(TextStyle::Small)
        .line_metrics(pt)
        .height()
}

struct WrapCursor {
    left: f32,
    x: f32,
    y: f32,
    max_w: f32,
    row_h: f32,
    placed_any: bool,
}

impl WrapCursor {
    fn new(left: f32, top: f32, max_w: f32, row_h: f32) -> WrapCursor {
        WrapCursor {
            left,
            x: left,
            y: top,
            max_w,
            row_h,
            placed_any: false,
        }
    }

    fn place(&mut self, w: f32) -> Rect {
        if self.x > self.left && (self.x - self.left) + w > self.max_w {
            self.x = self.left;
            self.y += self.row_h + ITEM_GAP_Y;
        }
        let rect = Rect::new(self.x, self.y, w, self.row_h);
        self.x += w + ITEM_GAP_X;
        self.placed_any = true;
        rect
    }

    fn height(&self) -> f32 {
        if self.placed_any {
            self.y + self.row_h
        } else {
            0.0
        }
    }
}

fn signer_chip_text(dot: &SignerStatusDot) -> String {
    format!("S{} {}", dot.slot, dot.presence.word())
}

/// `state_first_lines` wraps the backend summary so that the whole state shares the first line
/// with the name when it fits there, and its first word does otherwise. A name too long for that
/// room is ellipsized; the accessible value keeps it whole. When the state fits the line only by
/// itself, it leaves the name out.
fn state_first_lines(cx: &LayoutCx, name: &str, state: &str, text_w: f32) -> Vec<String> {
    let font = cx.fonts().for_style(TextStyle::Small);
    let pt = cx.theme().font_size(TextStyle::Small);
    let width = |text: &str| layout_line(font, &format!(" {text}"), pt).width + FIT_SLACK;
    let first_word = state.split(' ').next().unwrap_or_default();
    let whole = width(state);
    if whole > text_w && layout_line(font, state, pt).width + FIT_SLACK <= text_w {
        return wrap_backend_text(cx, state, text_w);
    }
    let reserved = if whole <= text_w {
        whole
    } else {
        width(first_word)
    };
    let room = (text_w - reserved).max(0.0);
    let shown = if layout_line(font, name, pt).width <= room {
        name.to_string()
    } else {
        ellipsize(font, name, pt, room)
    };
    let text = format!("{shown} {state}");
    wrap_backend_text(cx, text.trim(), text_w)
}

fn wrap_backend_text(cx: &LayoutCx, text: &str, max_w: f32) -> Vec<String> {
    let font = cx.fonts().for_style(TextStyle::Small);
    let pt = cx.theme().font_size(TextStyle::Small);
    let limit = max_w.max(1.0);
    let mut out = Vec::new();
    for line in wrap(font, text, pt, limit) {
        if layout_line(font, &line, pt).width <= limit {
            out.push(line);
        } else {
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
    }
    out
}

fn chip_width(cx: &LayoutCx, text: &str, max_w: f32) -> f32 {
    (ICON_SIZE + ICON_GAP + non_neg(cx.measure_line(text, TextStyle::Small).w)).min(max_w)
}

fn paint_wrapped_lines(cx: &mut PaintCx, rect: Rect, lines: &[String], color: Color) {
    let tx = rect.x + ICON_SIZE + ICON_GAP;
    let lh = small_line_h(cx);
    for (idx, line) in lines.iter().enumerate() {
        cx.draw_text(
            line,
            Point::new(tx, rect.y + idx as f32 * lh),
            TextStyle::Small,
            color,
        );
    }
}

fn paint_chip_text(cx: &mut PaintCx, rect: Rect, text: &str, color: Color) {
    let tx = rect.x + ICON_SIZE + ICON_GAP;
    let max_w = (rect.right() - tx).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    let pt = cx.theme().font_size(TextStyle::Small);
    let shown = ellipsize(cx.fonts().for_style(TextStyle::Small), text, pt, max_w);
    let ty = rect.y + (rect.h - small_line_h(cx)).max(0.0) * 0.5;
    cx.draw_text(&shown, Point::new(tx, ty), TextStyle::Small, color);
}
