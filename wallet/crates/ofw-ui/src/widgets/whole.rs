//! This module holds the chrome's whole-or-nothing rules. An amount is drawn whole or not at all:
//! a wrap breaks it only at spaces, a word too wide for a line gives way to a note, and a painter
//! skips an amount that the clip would cut. A control keeps its actions only while its container
//! shows all of it.

use ofw_font::{layout_line, wrap, Font};
use ofw_raster::Color;

use crate::geometry::{non_neg, Point, Rect};
use crate::render::PaintCx;
use crate::theme::TextStyle;

/// `AMOUNT_HIDDEN` stands in for an amount whose digits are wider than the room for them, because
/// digits split across lines or cut by a clip read as another amount.
pub(crate) const AMOUNT_HIDDEN: &str = "Widen to show amount";

/// `EDGE_SLACK` absorbs float rounding when one rectangle sits exactly on another's edge.
const EDGE_SLACK: f32 = 0.01;

/// `encloses` reports whether `outer` holds all of `inner`.
pub(crate) fn encloses(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - EDGE_SLACK
        && inner.y >= outer.y - EDGE_SLACK
        && inner.right() <= outer.right() + EDGE_SLACK
        && inner.bottom() <= outer.bottom() + EDGE_SLACK
}

/// `amount_lines` wraps amount text at spaces into lines no wider than `max_w`. A word wider than
/// a line would split inside its digits, so the note [`AMOUNT_HIDDEN`] replaces the amount.
pub(crate) fn amount_lines(font: &Font<'_>, text: &str, pt: f32, max_w: f32) -> Vec<String> {
    let limit = max_w.max(1.0);
    whole_word_lines(font, text, pt, limit).unwrap_or_else(|| wrap(font, AMOUNT_HIDDEN, pt, limit))
}

fn whole_word_lines(font: &Font<'_>, text: &str, pt: f32, limit: f32) -> Option<Vec<String>> {
    let fits = |s: &str| layout_line(font, s, pt).width <= limit;
    let (mut lines, mut line) = (Vec::new(), String::new());
    for word in text.split_whitespace() {
        if !fits(word) {
            return None;
        }
        let joined = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&joined) {
            line = joined;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    lines.push(line);
    Some(lines)
}

/// `draw_amount_lines` draws `lines` top-down from `at` only when the clip shows all of them. It
/// returns the height the lines take either way, so the layout below them stays put.
pub(crate) fn draw_amount_lines(
    cx: &mut PaintCx,
    at: Point,
    lines: &[String],
    style: TextStyle,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let lh = font.line_metrics(pt).height();
    let width = lines
        .iter()
        .map(|l| non_neg(layout_line(font, l, pt).width))
        .fold(0.0_f32, f32::max);
    let block = Rect::new(at.x, at.y, width, lines.len() as f32 * lh);
    if cx.shows_whole(block) {
        for (i, line) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            cx.draw_text(line, Point::new(at.x, at.y + i as f32 * lh), style, color);
        }
    }
    block.h
}

#[cfg(test)]
mod tests {
    use super::{amount_lines, encloses, AMOUNT_HIDDEN};
    use crate::fonts::Fonts;
    use crate::geometry::Rect;
    use crate::theme::{TextStyle, Theme};

    #[test]
    fn amount_lines_never_split_digits_at_any_width() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let (font, pt) = (
            fonts.for_style(TextStyle::Mono),
            theme.font_size(TextStyle::Mono),
        );
        for amount in [
            "0.00000001 BTC",
            "21000000.00000000 BTC",
            "Fee 0.00001000 BTC",
        ] {
            let words: Vec<&str> = amount.split(' ').collect();
            for w in 1..400 {
                let lines = amount_lines(font, amount, pt, w as f32);
                let joined = lines.join(" ");
                let whole = joined.split(' ').eq(words.iter().copied());
                let digits = joined.contains(|c: char| c.is_ascii_digit());
                assert!(whole || !digits, "{amount} at {w}: {lines:?}");
                assert!(w < 300 || whole, "{amount} fits at {w}");
            }
            let narrow = amount_lines(font, amount, pt, 20.0).concat();
            assert_eq!(narrow, AMOUNT_HIDDEN.replace(' ', ""));
        }
    }

    #[test]
    fn encloses_requires_every_edge_inside() {
        let outer = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(encloses(outer, Rect::new(0.0, 0.0, 10.0, 10.0)));
        assert!(!encloses(outer, Rect::new(0.0, 5.0, 10.0, 6.0)));
        assert!(!encloses(outer, Rect::new(-1.0, 0.0, 4.0, 4.0)));
    }
}
