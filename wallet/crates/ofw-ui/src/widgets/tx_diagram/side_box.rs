//! The primary line of an input or output box can lose its middle to an ellipsis. Keep the
//! original scalar positions of the glyphs that survive, so a hit on the suffix finds the right
//! character even if the identifier contains a literal ellipsis.

use ofw_font::{ellipsize, layout_line, Font};

use super::model::BoxLines;
use super::paint_text::{BoxRows, BOX_PAD_X};
use crate::fonts::measure_cells;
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
        let mut bounds = vec![Rect::new(line.x, line.y, 0.0, 0.0); len];
        for cell in &self.cells {
            if cell.index < shown {
                bounds[cell.index] = Rect::new(line.x + cell.x, line.y, cell.width, line.h);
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
    if layout_line(font, text, pt).width <= width {
        return (len, 0);
    }
    let chars: Vec<_> = text.chars().collect();
    *text = ellipsize(font, text, pt, width);
    let mut ends = (text.chars().count().saturating_sub(1), 0);
    for keep in MIN_END_CHARS..len.div_ceil(2) {
        let (candidate, kept) = joined_ends(font, &chars, keep);
        if layout_line(font, &candidate, pt).width > width {
            break;
        }
        *text = candidate;
        ends = kept;
    }
    ends
}

/// A mark belongs to its base, never to the inserted ellipsis. Move both cuts
/// past zero-advance marks and keep the resulting source lengths separately.
fn joined_ends(font: &Font<'_>, chars: &[char], keep: usize) -> (String, (usize, usize)) {
    let after_marks = |i: usize| {
        let marks = chars[i..]
            .iter()
            .take_while(|&&c| font.advance(font.glyph(c)) == 0.0);
        i + marks.count()
    };
    let head = after_marks(keep);
    let tail = after_marks(chars.len() - keep);
    let mut text: String = chars[..head].iter().collect();
    text.push('…');
    text.extend(&chars[tail..]);
    (text, (head, chars.len() - tail))
}
