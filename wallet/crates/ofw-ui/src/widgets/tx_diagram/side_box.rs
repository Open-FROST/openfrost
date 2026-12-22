//! The primary line of an input or output box can lose its middle to an ellipsis. Keep the
//! original scalar positions of the glyphs that survive, so a hit on the suffix finds the right
//! character even if the identifier contains a literal ellipsis.

use ofw_font::{layout_line, Font};

use super::model::BoxLines;
use super::paint_text::{BoxRows, BOX_PAD_X};
use crate::fonts::{ellipsize, measure_cells};
use crate::geometry::{Point, Rect};
use crate::theme::TextStyle;
use crate::widget::LayoutCx;

const MIN_END_CHARS: usize = 2;

#[derive(Clone, Debug)]
pub(super) struct SideBox {
    pub(super) rect: Rect,
    pub(super) lines: BoxLines,
    small_h: f32,
    cells: Vec<Cell>,
}

#[derive(Clone, Debug)]
struct Cell {
    index: usize,
    x: f32,
    width: f32,
}

impl SideBox {
    pub(super) fn new(cx: &LayoutCx, rect: Rect, mut lines: BoxLines) -> Self {
        let font = cx.fonts().for_style(TextStyle::Small);
        let pt = cx.theme().font_size(TextStyle::Small);
        let width = (rect.w - BOX_PAD_X * 2.0).max(0.0);
        let cells = fit_primary(font, &mut lines.primary, pt, width);
        Self {
            rect,
            lines,
            small_h: cx.line_height(TextStyle::Small),
            cells,
        }
    }

    pub(super) fn rows(&self, origin: Point) -> BoxRows {
        BoxRows::new(
            self.rect.translate(origin),
            self.small_h,
            self.lines.tag.is_some(),
        )
    }

    /// A scalar hidden by either ellipsis has no painted area. The last character of a capped
    /// line is itself a replacement, so only indices below `shown` belong to the identifier.
    pub(super) fn bounds(&self, line: Rect, len: usize, shown: usize) -> Vec<Rect> {
        if line.is_empty() || !self.cells.iter().any(|c| c.index < shown && c.width > 0.0) {
            return Vec::new();
        }
        let mut bounds = vec![Rect::new(line.x, line.y, 0.0, 0.0); len];
        for cell in &self.cells {
            if cell.index < shown {
                // A painted mark shares its base's hit area. A zero-width cell
                // would vanish from a visible range computed by intersection.
                bounds[cell.index] = if cell.width == 0.0 && cell.index > 0 {
                    bounds[cell.index - 1]
                } else {
                    Rect::new(line.x + cell.x, line.y, cell.width, line.h)
                };
            }
        }
        bounds
    }
}

/// Keep the cells in the same order as the glyphs paint draws. A synthetic ellipsis has no index
/// in the source text.
fn fit_primary(font: &Font<'_>, text: &mut String, pt: f32, width: f32) -> Vec<Cell> {
    let len = text.chars().count();
    let (head, tail) = fit_ends(font, text, len, pt, width);
    let (cells, _) = measure_cells(font, text, pt);
    cells
        .into_iter()
        .enumerate()
        .filter_map(|(i, (x, width))| {
            let index = match i.cmp(&head) {
                std::cmp::Ordering::Less => i,
                std::cmp::Ordering::Equal => return None,
                std::cmp::Ordering::Greater => len - tail + (i - head - 1),
            };
            Some(Cell { index, x, width })
        })
        .collect()
}

/// Return the number of original characters on each side of the inserted ellipsis. A very
/// narrow box falls back to a prefix, or to an empty line when even the ellipsis cannot fit.
fn fit_ends(font: &Font<'_>, text: &mut String, len: usize, pt: f32, width: f32) -> (usize, usize) {
    if width <= 0.0 {
        text.clear();
        return (0, 0);
    }
    // The prefix fitter stops at the first overflow, even for a very long script.
    let mut best = ellipsize(font, text, pt, width);
    if best == *text {
        return (len, 0);
    }
    let mut ends = (best.chars().count().saturating_sub(1), 0);
    search_ends(len, |keep| {
        let (candidate, kept) = joined_ends(font, text, keep);
        if layout_line(font, &candidate, pt).width > width {
            return false;
        }
        best = candidate;
        ends = kept;
        true
    });
    *text = best;
    ends
}

/// Double until a candidate overflows, then bisect. A narrow box only needs
/// short candidates, regardless of the length of the omitted middle.
fn search_ends(len: usize, mut fits: impl FnMut(usize) -> bool) {
    let mut low = MIN_END_CHARS;
    let mut high = len.div_ceil(2);
    let mut probe = low;
    while probe < high && fits(probe) {
        low = probe + 1;
        probe *= 2;
    }
    high = high.min(probe);
    while low < high {
        let mid = low + (high - low) / 2;
        if fits(mid) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
}

/// A mark belongs to its base, never to the inserted ellipsis. Move both cuts
/// past the marks and keep the resulting source lengths separately.
fn joined_ends(font: &Font<'_>, raw: &str, keep: usize) -> (String, (usize, usize)) {
    #[cfg(test)]
    tests::CHECKS.set(tests::CHECKS.get() + 1);
    let mark = |c| crate::fonts::follows_base(font, c);
    let mut chars = raw.chars();
    let mut text: String = chars.by_ref().take(keep).collect();
    text.extend(chars.take_while(|&c| mark(c)));
    let head = text.chars().count();
    let tail = raw
        .char_indices()
        .nth_back(keep - 1)
        .map_or("", |(i, _)| &raw[i..]);
    let tail = tail.trim_start_matches(mark);
    text.push('…');
    text.push_str(tail);
    (text, (head, tail.chars().count()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fonts, Theme};

    thread_local! {
        pub(super) static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn long_script_needs_only_logarithmic_fit_checks() {
        const WIDTH: f32 = 8192.0;
        let fonts = Fonts::bundled();
        let font = fonts.for_style(TextStyle::Small);
        let pt = Theme::light().font_size(TextStyle::Small);
        let len = super::super::model::MAX_SCRIPT_CHARS;
        let mut text = "a".repeat(len);
        CHECKS.set(0);
        let (head, tail) = fit_ends(font, &mut text, len, pt, WIDTH);
        let checks = CHECKS.get();
        assert!(checks <= 2 * len.ilog2() as usize, "{checks} fit checks");
        assert_eq!(head, tail);
        assert!(layout_line(font, &text, pt).width <= WIDTH);
        assert!(layout_line(font, &format!("a{text}a"), pt).width > WIDTH);
    }

    #[test]
    fn a_middle_cut_respects_marks_with_positive_fallback_advances() {
        let fonts = Fonts::bundled();
        let font = fonts.for_style(TextStyle::Small);
        for mark in ['\u{0483}', '\u{1ab0}', '\u{3099}', '\u{093e}'] {
            let raw = format!("ab{mark}cdefg{mark}h");
            let (shown, kept) = joined_ends(font, &raw, 2);
            assert_eq!(shown, format!("ab{mark}…h"), "mark U+{:04X}", mark as u32);
            assert_eq!(kept, (3, 1));
        }
    }

    #[test]
    fn narrow_prefix_fallback_cannot_drop_only_the_voicing_mark() {
        let fonts = Fonts::bundled();
        let font = fonts.for_style(TextStyle::Small);
        let pt = Theme::light().font_size(TextStyle::Small);
        let mut text = String::from("a\u{3099}bcdefgh");
        let width = layout_line(font, "a…", pt).width;
        let len = text.chars().count();
        let kept = fit_ends(font, &mut text, len, pt, width);
        assert_eq!(text, "…");
        assert_eq!(kept, (0, 0));
    }
}
