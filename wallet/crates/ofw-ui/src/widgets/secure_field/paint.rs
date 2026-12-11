//! This module paints [`SecureTextField`] masked bullets or zero-allocation single-glyph reveals.

use std::sync::OnceLock;

use ofw_font::Font;
use ofw_raster::Color;

use super::safe_char::safe_secret_char;
use super::{SecureTextField, PAD_X};
use crate::geometry::{Point, Rect};
use crate::render::{Fonts, PaintCx};
use crate::theme::{TextStyle, CORNER_RADIUS};

const BORDER_NORMAL: f32 = 1.0;
const BORDER_INVALID: f32 = 2.0;
const SEL_BORDER: f32 = 1.0;
const CARET_WIDTH: f32 = 1.0;
const BULLET_DIAMETER: f32 = 6.0;
const BULLET_STEP: f32 = 10.0;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;
const HALF: f32 = 0.5;

static SCROLL_FONTS: OnceLock<Fonts> = OnceLock::new();

impl SecureTextField {
    pub(super) fn sync_scroll_default(&mut self) {
        let font = SCROLL_FONTS
            .get_or_init(Fonts::bundled)
            .for_style(TextStyle::Body);
        self.sync_scroll(font, self.last_font_pt);
    }

    pub(super) fn sync_scroll(&mut self, font: &Font, pt: f32) {
        let inner_w = (self.size.w - PAD_X * 2.0).max(0.0);
        if inner_w <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let cx_pos = self.offset_x(font, pt, self.buf.caret);
        let total_w = self.offset_x(font, pt, usize::MAX);
        if cx_pos < self.scroll_x {
            self.scroll_x = cx_pos;
        } else if cx_pos + CARET_WIDTH > self.scroll_x + inner_w {
            self.scroll_x = (cx_pos + CARET_WIDTH - inner_w).max(0.0);
        }
        let max_scroll = (total_w + CARET_WIDTH - inner_w).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);
    }

    pub(super) fn hit_offset(&self, font: &Font, pt: f32, local_x: f32) -> usize {
        let text_x = local_x - PAD_X + self.scroll_x;
        if !self.reveal {
            let count = self.buf.char_count();
            if text_x <= 0.0 {
                return 0;
            }
            return ((text_x / BULLET_STEP).round().max(0.0) as usize).min(count);
        }
        let scale = font_scale(font, pt);
        let mut x = 0.0_f32;
        for (idx, c) in self.buf.as_str().chars().enumerate() {
            let adv = char_advance(font, scale, c);
            if text_x < x + adv * HALF {
                return idx;
            }
            x += adv;
        }
        self.buf.char_count()
    }

    pub(super) fn paint_field(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let bounds = self.local_rect();
        self.paint_box(cx, bounds);
        let clip = bounds.inset(BORDER_INVALID);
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
        let (width, border) = if self.invalid {
            (BORDER_INVALID, theme.bad)
        } else {
            (BORDER_NORMAL, theme.ink)
        };
        paint_bordered(cx, bounds, width, border, theme.surface);
    }

    fn paint_contents(&self, cx: &mut PaintCx, bounds: Rect) {
        let theme = *cx.theme();
        let pt = theme.font_size(TextStyle::Body);
        let font = cx.fonts().for_style(TextStyle::Body).clone();
        let line_h = font.line_metrics(pt).height().max(0.0);
        let text_y = bounds.y + (bounds.h - line_h).max(0.0) * HALF;
        let text_x = bounds.x + PAD_X - self.scroll_x;

        self.paint_selection(cx, &font, pt, text_x, text_y, line_h);
        if self.buf.is_empty() {
            if !self.placeholder.is_empty() {
                cx.draw_text(
                    &self.placeholder,
                    Point::new(bounds.x + PAD_X, text_y),
                    TextStyle::Body,
                    theme.muted_text,
                );
            }
        } else if self.reveal {
            self.paint_revealed(cx, &font, text_x, text_y, pt, theme.ink);
        } else {
            self.paint_bullets(cx, text_x, bounds, theme.ink);
        }
        self.paint_caret(cx, &font, pt, text_x, text_y, line_h);
    }

    fn paint_bullets(&self, cx: &mut PaintCx, text_x: f32, bounds: Rect, ink: Color) {
        let count = self.buf.char_count();
        let dot_y = bounds.y + (bounds.h - BULLET_DIAMETER).max(0.0) * HALF;
        let pad = (BULLET_STEP - BULLET_DIAMETER) * HALF;
        let radius = BULLET_DIAMETER * HALF;
        for i in 0..count {
            let dot_x = text_x + i as f32 * BULLET_STEP + pad;
            let dot = Rect::new(dot_x, dot_y, BULLET_DIAMETER, BULLET_DIAMETER);
            cx.fill_rounded_rect(dot, radius, ink);
        }
    }

    fn paint_revealed(
        &self,
        cx: &mut PaintCx,
        font: &Font,
        text_x: f32,
        text_y: f32,
        pt: f32,
        ink: Color,
    ) {
        let scale = font_scale(font, pt);
        let mut x = text_x;
        for c in self.buf.as_str().chars() {
            let gid = font.glyph(safe_secret_char(c));
            cx.draw_glyph(gid, Point::new(x, text_y), TextStyle::Body, ink);
            x += font.advance(gid) * scale;
        }
    }

    fn paint_selection(
        &self,
        cx: &mut PaintCx,
        font: &Font,
        pt: f32,
        text_x: f32,
        text_y: f32,
        line_h: f32,
    ) {
        let (start, end) = self.buf.selection();
        if start >= end {
            return;
        }
        let x0 = text_x + self.offset_x(font, pt, start);
        let x1 = text_x + self.offset_x(font, pt, end);
        let sel = Rect::new(x0, text_y, (x1 - x0).max(0.0), line_h);
        if sel.is_empty() {
            return;
        }
        let theme = *cx.theme();
        cx.fill_rect(sel, theme.accent);
        cx.stroke_rect(sel, SEL_BORDER, theme.ink);
    }

    fn paint_caret(
        &self,
        cx: &mut PaintCx,
        font: &Font,
        pt: f32,
        text_x: f32,
        text_y: f32,
        line_h: f32,
    ) {
        if self.disabled || !cx.is_focused(self.id) {
            return;
        }
        let x = text_x + self.offset_x(font, pt, self.buf.caret);
        cx.fill_rect(Rect::new(x, text_y, CARET_WIDTH, line_h), cx.theme().ink);
    }

    fn offset_x(&self, font: &Font, pt: f32, index: usize) -> f32 {
        if !self.reveal {
            return index.min(self.buf.char_count()) as f32 * BULLET_STEP;
        }
        let scale = font_scale(font, pt);
        let mut x = 0.0_f32;
        for c in self.buf.as_str().chars().take(index) {
            x += char_advance(font, scale, c);
        }
        x
    }
}

fn font_scale(font: &Font, pt: f32) -> f32 {
    if pt.is_finite() && pt > 0.0 {
        pt / f32::from(font.units_per_em())
    } else {
        0.0
    }
}

fn char_advance(font: &Font, scale: f32, c: char) -> f32 {
    font.advance(font.glyph(safe_secret_char(c))) * scale
}

fn paint_bordered(cx: &mut PaintCx, bounds: Rect, width: f32, border: Color, fill: Color) {
    cx.fill_rounded_rect(bounds, CORNER_RADIUS, border);
    let inner = bounds.inset(width);
    if !inner.is_empty() {
        cx.fill_rounded_rect(inner, (CORNER_RADIUS - width).max(0.0), fill);
    }
}
