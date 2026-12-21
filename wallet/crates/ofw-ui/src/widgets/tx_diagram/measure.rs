//! This module measures flow column fit, exact wrapped card heights and visual warning lines for
//! [`super::TxDiagram`].

use super::model::{
    compute_fee, empty_side_lines, fee_display_parts, input_box_lines, output_box_lines, safe_or,
    BoxLines, TxModel,
};
use super::pages::PageSpec;
use super::paint_text::{
    measure_amount_height, measure_value_height, wrap_text, BOX_PAD_X, BOX_PAD_Y,
};
use super::side_box::SideBox;
use crate::geometry::{non_neg, Point, Rect};
use crate::theme::{TextStyle, MIN_TARGET_SIZE};
use crate::widget::LayoutCx;

const LINEAR_THRESHOLD_BASE: f32 = 520.0;
pub(super) const PAD: f32 = 12.0;
pub(super) const COL_GAP: f32 = 34.0;
pub(super) const BOX_GAP: f32 = 8.0;
/// This gap separates the card's metadata line from its warnings.
const WARNING_GAP: f32 = 4.0;
/// This slack under the card's last line keeps the card's border off its text.
const CARD_BOTTOM_SLACK: f32 = 4.0;

pub(super) fn flow_columns(max_w: f32) -> (f32, f32, [f32; 3]) {
    let avail = (max_w - PAD * 2.0 - COL_GAP * 2.0).max(0.0);
    let mid_w = (avail * 0.40).floor();
    let side_w = ((avail - mid_w) * 0.5).floor();
    let xs = [
        PAD,
        PAD + side_w + COL_GAP,
        PAD + side_w + mid_w + COL_GAP * 2.0,
    ];
    (side_w, mid_w, xs)
}

pub(super) fn fits_flow_mode(model: &TxModel, cx: &LayoutCx, max_w: f32, ps: &PageSpec) -> bool {
    if max_w < LINEAR_THRESHOLD_BASE * cx.theme().text_scale {
        return false;
    }
    let (side_w, mid_w, _) = flow_columns(max_w);
    let side_inner = (side_w - BOX_PAD_X * 2.0).max(0.0);
    let mid_inner = (mid_w - BOX_PAD_X * 2.0).max(0.0);
    let max_side = longest_side_amount_w(model, cx, ps);
    let fee = compute_fee(&model.inputs, &model.outputs);
    let (fee_line, rate_line) = fee_display_parts(fee, model.weight_wu);
    let fee_w = non_neg(cx.measure_line(&fee_line, TextStyle::Mono).w);
    let rate_w = rate_line
        .as_deref()
        .map_or(0.0, |r| non_neg(cx.measure_line(r, TextStyle::Mono).w));
    max_side <= side_inner && fee_w.max(rate_w) <= mid_inner
}

fn longest_side_amount_w(model: &TxModel, cx: &LayoutCx, ps: &PageSpec) -> f32 {
    let mut widest = 0.0_f32;
    for inp in &model.inputs[ps.inputs.range()] {
        let w = non_neg(
            cx.measure_line(&input_box_lines(inp).amount, TextStyle::Mono)
                .w,
        );
        widest = widest.max(w);
    }
    for out in &model.outputs[ps.outputs.range()] {
        let w = non_neg(
            cx.measure_line(&output_box_lines(out).amount, TextStyle::Mono)
                .w,
        );
        widest = widest.max(w);
    }
    widest
}

pub(super) fn measure_sides(
    model: &TxModel,
    cx: &LayoutCx,
    ps: &PageSpec,
    width: f32,
) -> (Vec<SideBox>, Vec<SideBox>) {
    let inputs = side_boxes(
        cx,
        model.inputs[ps.inputs.range()].iter().map(input_box_lines),
        ps.side_pager(ps.inputs, "Input", "Inputs"),
        (width, true),
    );
    let outputs = side_boxes(
        cx,
        model.outputs[ps.outputs.range()]
            .iter()
            .map(output_box_lines),
        ps.side_pager(ps.outputs, "Output", "Outputs"),
        (width, false),
    );
    (inputs, outputs)
}

/// `TextBlock` is a run of wrapped small text and the rect it takes.
#[derive(Clone, Debug, Default)]
pub(super) struct TextBlock {
    pub(super) rect: Rect,
    pub(super) lines: Vec<String>,
    /// Only warning details expose individual characters. The pager is one button.
    pub(super) cells: Vec<Rect>,
}

/// `TxCard` holds the measured transaction card. Its rects start at the card's top left corner
/// until layout places the card.
#[derive(Clone, Debug, Default)]
pub(super) struct TxCard {
    pub(super) scale: f32,
    pub(super) h: f32,
    pub(super) fee: Rect,
    pub(super) warnings: Vec<TextBlock>,
    /// This block holds the warning pager line when the warnings span pages.
    pub(super) note: Option<TextBlock>,
}

impl TxCard {
    /// `translate` moves every rect of the card by `d`.
    pub(super) fn translate(&mut self, d: Point) {
        self.fee = self.fee.translate(d);
        for block in self.warnings.iter_mut().chain(self.note.as_mut()) {
            block.rect = block.rect.translate(d);
        }
    }
}

pub(super) fn measure_tx_card(model: &TxModel, cx: &LayoutCx, box_w: f32, ps: &PageSpec) -> TxCard {
    let inner_w = (box_w - BOX_PAD_X * 2.0).max(0.0);
    let small = non_neg(cx.line_height(TextStyle::Small));
    let fee = fee_rect(model, cx, inner_w);
    let warns = &model.warnings[ps.warnings.range()];
    let gap = warning_gap(warns, ps.warnings.paged);
    let mut y = fee.bottom() + small + gap;
    let warnings = warns
        .iter()
        .map(|w| warning_block(cx, w, inner_w, small, &mut y))
        .collect();
    // The warning pager stays inside the same text clip as the warnings.
    let mut note = ps
        .warning_note()
        .filter(|_| inner_w >= MIN_TARGET_SIZE)
        .map(|note| text_block(cx, &note, inner_w, small, &mut y))
        .filter(|note| !note.rect.is_empty());
    y += center_pager_row(&mut note);
    TxCard {
        scale: cx.scale(),
        h: (y + BOX_PAD_Y + CARD_BOTTOM_SLACK).ceil(),
        fee,
        warnings,
        note,
    }
}

fn warning_block(cx: &LayoutCx, raw: &str, width: f32, small: f32, y: &mut f32) -> TextBlock {
    let text = safe_or(raw, "Warning");
    let mut block = text_block(cx, &text, width, small, y);
    if !block.rect.is_empty() {
        block.cells = super::warning::line_cells(cx, &text, &block.lines, small, width);
    }
    block
}

fn text_block(cx: &LayoutCx, text: &str, width: f32, small: f32, y: &mut f32) -> TextBlock {
    if width == 0.0 {
        return TextBlock::default();
    }
    let lines = wrap_text(cx, text, width);
    let rect = Rect::new(BOX_PAD_X, *y, width, lines.len() as f32 * small);
    *y = rect.bottom();
    TextBlock {
        rect,
        lines,
        cells: Vec::new(),
    }
}

/// `fee_rect` measures the fee and fee rate lines under the card's heading.
fn fee_rect(model: &TxModel, cx: &LayoutCx, inner_w: f32) -> Rect {
    let top = BOX_PAD_Y + non_neg(cx.line_height(TextStyle::Strong));
    let fee = compute_fee(&model.inputs, &model.outputs);
    let (fee_line, rate_line) = fee_display_parts(fee, model.weight_wu);
    let rate_h = rate_line.map_or(0.0, |rate| measure_amount_height(cx, &rate, inner_w));
    let h = measure_amount_height(cx, &fee_line, inner_w) + rate_h;
    Rect::new(BOX_PAD_X, top, inner_w, h)
}

/// `center_pager_row` moves the warning pager's label to the middle of its row and gives the height
/// the row adds.
fn center_pager_row(note: &mut Option<TextBlock>) -> f32 {
    let Some(row) = note else {
        return 0.0;
    };
    let pad = target_pad(row.rect.h);
    row.rect.y += pad;
    2.0 * pad
}

/// `target_pad` gives the room above and below a pager label of height `text_h` that makes its row
/// at least `MIN_TARGET_SIZE` high.
pub(super) fn target_pad(text_h: f32) -> f32 {
    ((MIN_TARGET_SIZE - text_h) * 0.5).max(0.0)
}

fn measure_box_h(cx: &LayoutCx, lines: &BoxLines, inner_w: f32) -> f32 {
    let small = non_neg(cx.line_height(TextStyle::Small));
    let tag_h = if lines.tag.is_some() {
        small + 1.0
    } else {
        0.0
    };
    let amt_h = measure_value_height(cx, lines, inner_w);
    (small + 1.0 + tag_h + amt_h + BOX_PAD_Y * 2.0 + 1.0).ceil()
}

/// Include the pager and empty box here so every box uses the same fitting rule.
fn side_boxes(
    cx: &LayoutCx,
    items: impl Iterator<Item = BoxLines>,
    pager: Option<BoxLines>,
    (width, inputs): (f32, bool),
) -> Vec<SideBox> {
    let inner = (width - BOX_PAD_X * 2.0).max(1.0);
    let measure = |lines: BoxLines| {
        let height = measure_box_h(cx, &lines, inner);
        let height = if lines.is_label {
            height.max(MIN_TARGET_SIZE)
        } else {
            height
        };
        SideBox::new(cx, Rect::new(0.0, 0.0, width, height), lines)
    };
    // An exhausted page has no entries here, but the transaction still has this side.
    let paged = pager.is_some();
    let pager = pager.filter(|_| width >= MIN_TARGET_SIZE);
    let mut boxes: Vec<_> = items.chain(pager).map(measure).collect();
    if boxes.is_empty() && !paged {
        boxes.push(measure(empty_side_lines(inputs)));
    }
    boxes
}

fn warning_gap(warnings: &[String], paged: bool) -> f32 {
    if warnings.is_empty() && !paged {
        0.0
    } else {
        WARNING_GAP
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fonts, Theme};

    #[test]
    fn warning_pager_wraps_without_allocating_character_cells() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let cx = LayoutCx::new(&theme, &fonts, 1.0);
        let model = TxModel {
            version: 2,
            lock_time: 0,
            rbf_signaled: false,
            weight_wu: None,
            inputs: vec![],
            outputs: vec![],
            warnings: vec!["W".repeat(170); 5],
        };
        let page = PageSpec::new(&model, 0);
        let card = measure_tx_card(&model, &cx, 140.0, &page);
        assert!(card.warnings.iter().all(|w| !w.cells.is_empty()));
        let note = card.note.unwrap();
        assert!(note.lines.len() > 1);
        assert!(!note.rect.is_empty());
        assert_eq!(note.cells.capacity(), 0);
    }
}
