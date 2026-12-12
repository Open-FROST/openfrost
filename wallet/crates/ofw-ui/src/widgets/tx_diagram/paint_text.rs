//! This module paints individual [`super::TxDiagram`] boxes and single-line or middle-ellipsized
//! transaction text.

use ofw_font::{ellipsize, layout_line, wrap, Font};
use ofw_raster::Color;

use super::model::{safe_or, BoxLines};
use crate::geometry::{non_neg, Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;

pub(super) const BOX_PAD_X: f32 = 8.0;
pub(super) const BOX_PAD_Y: f32 = 5.0;
const MAX_VISUAL_WARNINGS: usize = 4;

pub(super) fn paint_box(
    cx: &mut PaintCx,
    rect: Rect,
    lines: &BoxLines,
    fill: Color,
    border: Color,
) {
    if rect.is_empty() {
        return;
    }
    let theme = *cx.theme();
    cx.fill_rounded_rect(rect, CORNER_RADIUS, fill);
    cx.stroke_rect(rect, 1.0, border);
    paint_box_lines(cx, rect, lines, theme);
}

fn paint_box_lines(cx: &mut PaintCx, rect: Rect, lines: &BoxLines, theme: crate::theme::Theme) {
    let w = (rect.w - BOX_PAD_X * 2.0).max(0.0);
    let (x, mut y) = (rect.x + BOX_PAD_X, rect.y + BOX_PAD_Y);
    let p = Point::new(x, y);
    y += draw_middle_line(cx, p, w, &lines.primary, TextStyle::Small, theme.muted_text) + 1.0;
    if let Some(tag) = &lines.tag {
        y += draw_line(cx, Point::new(x, y), w, tag, TextStyle::Small, theme.ink) + 1.0;
    }
    let _ = draw_wrapped_lines(
        cx,
        Point::new(x, y),
        w,
        &lines.amount,
        TextStyle::Mono,
        theme.ink,
    );
}

pub(super) fn wrap_exact_lines(font: &Font<'_>, text: &str, pt: f32, max_w: f32) -> Vec<String> {
    let limit = max_w.max(1.0);
    let mut out = Vec::new();
    for line in wrap(font, text, pt, limit) {
        if layout_line(font, &line, pt).width <= limit {
            out.push(line);
        } else {
            split_long_token(font, &line, pt, limit, &mut out);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn split_long_token(font: &Font<'_>, text: &str, pt: f32, limit: f32, out: &mut Vec<String>) {
    let mut cur = String::new();
    for ch in text.chars() {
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

pub(super) fn measure_wrapped_height(cx: &LayoutCx, text: &str, style: TextStyle, w: f32) -> f32 {
    let pt = cx.theme().font_size(style);
    let lines = wrap_exact_lines(cx.fonts().for_style(style), text, pt, w);
    lines.len() as f32 * non_neg(cx.line_height(style))
}

pub(super) fn wrap_warnings(cx: &LayoutCx, warnings: &[String], w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let pt = cx.theme().font_size(TextStyle::Small);
    let font = cx.fonts().for_style(TextStyle::Small);
    let limit = w.max(1.0);
    for warn in warnings.iter().take(MAX_VISUAL_WARNINGS) {
        lines.extend(wrap(font, &safe_or(warn, "Warning"), pt, limit));
    }
    if warnings.len() > MAX_VISUAL_WARNINGS {
        let extra = warnings.len() - MAX_VISUAL_WARNINGS;
        let msg = format!("+ {extra} more warnings in linear details");
        lines.extend(wrap(font, &msg, pt, limit));
    }
    lines
}

pub(super) fn draw_wrapped_lines(
    cx: &mut PaintCx,
    at: Point,
    max_w: f32,
    text: &str,
    style: TextStyle,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let lh = font.line_metrics(pt).height();
    let lines = wrap_exact_lines(font, text, pt, max_w);
    for (i, line) in lines.iter().enumerate() {
        if !line.is_empty() {
            cx.draw_text(line, Point::new(at.x, at.y + i as f32 * lh), style, color);
        }
    }
    lines.len() as f32 * lh
}

pub(super) fn draw_line(
    cx: &mut PaintCx,
    at: Point,
    max_w: f32,
    text: &str,
    style: TextStyle,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let lh = font.line_metrics(pt).height();
    if max_w > 0.0 {
        let shown = ellipsize(font, text, pt, max_w);
        if !shown.is_empty() {
            cx.draw_text(&shown, at, style, color);
        }
    }
    lh
}

fn draw_middle_line(
    cx: &mut PaintCx,
    at: Point,
    max_w: f32,
    text: &str,
    style: TextStyle,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let lh = font.line_metrics(pt).height();
    if max_w > 0.0 {
        let shown = middle_ellipsize(font, text, pt, max_w);
        if !shown.is_empty() {
            cx.draw_text(&shown, at, style, color);
        }
    }
    lh
}

fn middle_ellipsize(font: &Font<'_>, text: &str, pt: f32, max_w: f32) -> String {
    if layout_line(font, text, pt).width <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 4 {
        return ellipsize(font, text, pt, max_w);
    }
    let mut best = ellipsize(font, text, pt, max_w);
    let mut keep = 2_usize;
    while keep * 2 < chars.len() {
        let head: String = chars[..keep].iter().collect();
        let tail: String = chars[chars.len() - keep..].iter().collect();
        let cand = format!("{head}\u{2026}{tail}");
        if layout_line(font, &cand, pt).width <= max_w {
            best = cand;
            keep += 1;
        } else {
            break;
        }
    }
    best
}
