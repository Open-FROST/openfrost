//! This module paints individual [`super::TxDiagram`] boxes and single-line or middle-ellipsized
//! transaction text.

use ofw_font::{ellipsize, layout_line, wrap, Font};
use ofw_raster::Color;

use super::model::BoxLines;
use crate::geometry::{non_neg, Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;
use crate::widgets::whole::{amount_lines, draw_amount_lines};

pub(super) const BOX_PAD_X: f32 = 8.0;
pub(super) const BOX_PAD_Y: f32 = 5.0;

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

/// `BoxRows` holds where a box paints its lines: the primary line at the top, the tag line under
/// it when the box has one, and the amount or pager label in the rest of the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoxRows {
    pub(super) primary: Rect,
    pub(super) tag: Option<Rect>,
    pub(super) value: Rect,
}

impl BoxRows {
    /// `new` places the rows of a box at `rect` whose small text lines are `small` high.
    pub(super) fn new(rect: Rect, small: f32, has_tag: bool) -> BoxRows {
        let (x, w) = (rect.x + BOX_PAD_X, (rect.w - BOX_PAD_X * 2.0).max(0.0));
        let primary = Rect::new(x, rect.y + BOX_PAD_Y, w, small);
        let tag = has_tag.then(|| Rect::new(x, primary.bottom() + 1.0, w, small));
        let top = tag.unwrap_or(primary).bottom() + 1.0;
        let h = (rect.bottom() - BOX_PAD_Y - 1.0 - top).max(0.0);
        BoxRows {
            primary,
            tag,
            value: Rect::new(x, top, w, h),
        }
    }
}

fn paint_box_lines(cx: &mut PaintCx, rect: Rect, lines: &BoxLines, theme: crate::theme::Theme) {
    let small_pt = theme.font_size(TextStyle::Small);
    let small = cx
        .fonts()
        .for_style(TextStyle::Small)
        .line_metrics(small_pt)
        .height();
    let rows = BoxRows::new(rect, small, lines.tag.is_some());
    let (p, w) = (rows.primary.origin(), rows.primary.w);
    draw_middle_line(cx, p, w, &lines.primary, TextStyle::Small, theme.muted_text);
    if let (Some(tag), Some(row)) = (&lines.tag, rows.tag) {
        let _ = draw_line(cx, row.origin(), w, tag, TextStyle::Small, theme.ink);
    }
    let pt = theme.font_size(TextStyle::Mono);
    let value = value_lines(cx.fonts().for_style(TextStyle::Mono), lines, pt, w);
    let at = rows.value.origin();
    if lines.is_label {
        draw_label_lines(cx, at, &value, theme.ink);
    } else {
        let _ = draw_amount_lines(cx, at, &value, TextStyle::Mono, theme.ink);
    }
}

/// `draw_label_lines` draws a pager's label line by line, so the clip cuts it like any text and a
/// line the clip shows stays readable. Only amounts hide whole.
fn draw_label_lines(cx: &mut PaintCx, at: Point, lines: &[String], color: Color) {
    let pt = cx.theme().font_size(TextStyle::Mono);
    let lh = cx
        .fonts()
        .for_style(TextStyle::Mono)
        .line_metrics(pt)
        .height();
    for (i, line) in lines.iter().enumerate() {
        cx.draw_text(
            line,
            Point::new(at.x, at.y + i as f32 * lh),
            TextStyle::Mono,
            color,
        );
    }
}

/// `value_lines` wraps a box's last text to `w`: an amount by the whole-amount rule, and a pager's
/// label like any text, so a narrow pager never claims to hide an amount.
fn value_lines(font: &Font<'_>, lines: &BoxLines, pt: f32, w: f32) -> Vec<String> {
    if lines.is_label {
        wrap(font, &lines.amount, pt, w.max(1.0))
    } else {
        amount_lines(font, &lines.amount, pt, w)
    }
}

/// `measure_value_height` measures a box's last text as `paint_box` wraps it.
pub(super) fn measure_value_height(cx: &LayoutCx, lines: &BoxLines, w: f32) -> f32 {
    let pt = cx.theme().font_size(TextStyle::Mono);
    let value = value_lines(cx.fonts().for_style(TextStyle::Mono), lines, pt, w);
    value.len() as f32 * non_neg(cx.line_height(TextStyle::Mono))
}

/// `measure_amount_height` measures amount text wrapped by the whole-amount rule.
pub(super) fn measure_amount_height(cx: &LayoutCx, text: &str, w: f32) -> f32 {
    let pt = cx.theme().font_size(TextStyle::Mono);
    let lines = amount_lines(cx.fonts().for_style(TextStyle::Mono), text, pt, w);
    lines.len() as f32 * non_neg(cx.line_height(TextStyle::Mono))
}

/// `wrap_text` wraps small text to `w`, the lines a warning or the warning pager takes.
pub(super) fn wrap_text(cx: &LayoutCx, text: &str, w: f32) -> Vec<String> {
    let pt = cx.theme().font_size(TextStyle::Small);
    wrap(cx.fonts().for_style(TextStyle::Small), text, pt, w.max(1.0))
}

/// `draw_amount` draws amount text wrapped by the whole-amount rule, and only when the clip shows
/// all of it.
pub(super) fn draw_amount(
    cx: &mut PaintCx,
    at: Point,
    max_w: f32,
    text: &str,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(TextStyle::Mono);
    let lines = amount_lines(cx.fonts().for_style(TextStyle::Mono), text, pt, max_w);
    draw_amount_lines(cx, at, &lines, TextStyle::Mono, color)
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
) {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    if max_w > 0.0 {
        let shown = middle_ellipsize(font, text, pt, max_w);
        if !shown.is_empty() {
            cx.draw_text(&shown, at, style, color);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::{value_lines, BoxLines};
    use crate::fonts::Fonts;
    use crate::theme::{TextStyle, Theme};
    use crate::widgets::whole::AMOUNT_HIDDEN;

    fn last_line(amount: &str, is_label: bool) -> BoxLines {
        BoxLines {
            primary: "Outputs 32–33 of 33".into(),
            tag: None,
            amount: amount.into(),
            is_label,
        }
    }

    #[test]
    fn a_pager_label_wraps_as_text_while_an_amount_keeps_its_rule() {
        let (theme, fonts) = (Theme::light().with_text_scale(2.0), Fonts::bundled());
        let (font, pt) = (
            fonts.for_style(TextStyle::Mono),
            theme.font_size(TextStyle::Mono),
        );
        let label = "Page 2 of 3 · Next";
        let glyphs = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        for w in (1..=400).map(|w| w as f32) {
            let wrapped = value_lines(font, &last_line(label, true), pt, w).concat();
            assert_eq!(glyphs(&wrapped), glyphs(label), "width {w}");
        }
        let amount = value_lines(font, &last_line("0.00001000 BTC", false), pt, 20.0);
        assert_eq!(glyphs(&amount.concat()), glyphs(AMOUNT_HIDDEN));
    }
}
