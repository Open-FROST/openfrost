//! Map the characters of a navigable warning to the lines on the transaction card.

use super::measure::TextBlock;
use super::model::MAX_LABEL_CHARS;
use crate::access_escape::{a11y_name, escaped_widths, paint_label};
use crate::fonts::measure_cells;
use crate::{LayoutCx, Rect, TextInfo, TextStyle};

const DETAIL_CHARS: usize = 65_536;

/// Wrapping drops spaces at line ends and merges consecutive spaces.
/// Keep an empty cell for each skipped space so later glyphs keep their offsets.
pub(super) fn line_cells(
    cx: &LayoutCx,
    text: &str,
    lines: &[String],
    h: f32,
    width: f32,
) -> Vec<Rect> {
    let style = TextStyle::Small;
    let font = cx.fonts().for_style(style);
    let pt = cx.theme().font_size(style);
    let mut source = text.chars().enumerate();
    let mut cells = vec![Rect::ZERO; text.chars().count()];
    for (row, line) in lines.iter().enumerate() {
        let (advances, _) = measure_cells(font, line, pt);
        let mut previous = Rect::ZERO;
        for (glyph, (x, w)) in line.chars().zip(advances) {
            let Some((index, _)) = source.find(|&(_, c)| c == glyph) else {
                break;
            };
            if w > 0.0 {
                // Wrapping keeps at least one glyph even if it overflows the line.
                let visible = w.min((width - x).max(0.0));
                previous = Rect::new(x, row as f32 * h, visible, h);
            }
            cells[index] = previous;
        }
    }
    cells
}

pub(super) fn details(raw: &str, block: &TextBlock, bounds: Rect, scale: f32) -> TextInfo {
    let origin = bounds.origin();
    let value = a11y_name("", raw, DETAIL_CHARS);
    let mut shown = paint_label(raw, MAX_LABEL_CHARS);
    if raw.chars().nth(MAX_LABEL_CHARS).is_some() {
        // The ellipsis replaces a source character and has no token in the detail.
        shown.pop();
    }
    let mut char_bounds = Vec::with_capacity(value.chars().count());
    if !bounds.is_empty() {
        for (width, cell) in escaped_widths(raw, &shown).zip(&block.cells) {
            let rect = super::layout::painted_bounds(cell.translate(origin), scale);
            char_bounds.extend(std::iter::repeat_n(rect, width));
        }
    }
    char_bounds.resize(
        value.chars().count(),
        Rect::new(origin.x, origin.y, 0.0, 0.0),
    );
    TextInfo {
        value,
        char_bounds,
        ..TextInfo::default()
    }
}
