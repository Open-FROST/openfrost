//! Map the characters of a navigable warning to the lines on the transaction card.

use super::measure::TextBlock;
use super::model::MAX_LABEL_CHARS;
use crate::access_escape::{a11y_name, escaped_widths, paint_label};
use crate::fonts::measure_cells;
use crate::{LayoutCx, Point, Rect, TextInfo, TextStyle};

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

/// The viewport can leave a strip of a line that covers no device pixels.
pub(super) fn visible(rect: Rect, clip: Rect, scale: f32) -> Rect {
    let clipped = rect
        .intersect(clip)
        .unwrap_or(Rect::new(rect.x, rect.y, 0.0, 0.0));
    super::layout::painted_bounds(clipped, scale)
}

fn painted_prefix(raw: &str) -> String {
    let mut shown = paint_label(raw, MAX_LABEL_CHARS);
    if raw.chars().nth(MAX_LABEL_CHARS).is_some() {
        // The ellipsis replaces a source character and has no token in the detail.
        shown.pop();
    }
    shown
}

pub(super) fn details(
    raw: &str,
    block: &TextBlock,
    origin: Point,
    bounds: Rect,
    scale: f32,
) -> TextInfo {
    let value = a11y_name("", raw, DETAIL_CHARS);
    let mut char_bounds = Vec::with_capacity(value.chars().count());
    if !bounds.is_empty() {
        let shown = painted_prefix(raw);
        for (width, cell) in escaped_widths(raw, &shown).zip(&block.cells) {
            // Cells start at the original block, even when its first line has scrolled away.
            let rect = visible(cell.translate(origin), bounds, scale);
            char_bounds.extend(std::iter::repeat_n(rect, width));
        }
    }
    char_bounds.resize(
        value.chars().count(),
        Rect::new(origin.x, origin.y, 0.0, 0.0),
    );
    TextInfo {
        value: value.into_string(),
        char_bounds,
        ..TextInfo::default()
    }
}
