//! This module computes 3-column flow and vertical linear geometry for [`super::TxDiagram`].

use super::model::{TxModel, MAX_VISUAL_FLOW_NODES};
use crate::geometry::{non_neg, Rect, Size};
use crate::theme::TextStyle;
use crate::widget::LayoutCx;

const LINEAR_THRESHOLD_BASE: f32 = 520.0;
pub(super) const PAD: f32 = 12.0;
const COL_GAP: f32 = 34.0;
const BOX_GAP: f32 = 8.0;
const BOX_PAD_Y: f32 = 6.0;
const SECTION_GAP: f32 = 10.0;

#[derive(Clone, Debug, Default)]
pub(super) struct DiagramLayout {
    pub(super) size: Size,
    pub(super) linear: bool,
    pub(super) inputs_group: Rect,
    pub(super) tx_group: Rect,
    pub(super) outputs_group: Rect,
    pub(super) details_group: Rect,
    pub(super) input_rects: Vec<Rect>,
    pub(super) input_overflow: usize,
    pub(super) output_rects: Vec<Rect>,
    pub(super) output_overflow: usize,
}

pub(super) fn visual_slot_count(total: usize) -> (usize, usize) {
    if total <= MAX_VISUAL_FLOW_NODES {
        (total, 0)
    } else {
        let shown = MAX_VISUAL_FLOW_NODES - 1;
        (shown, total - shown)
    }
}

pub(super) fn compute_layout(
    model: &TxModel,
    cx: &LayoutCx,
    max: Size,
    force_linear: bool,
) -> DiagramLayout {
    let max_w = non_neg(max.w);
    let max_h = non_neg(max.h);
    if max_w <= 0.0 || max_h <= 0.0 {
        return DiagramLayout::default();
    }
    let threshold = LINEAR_THRESHOLD_BASE * cx.theme().text_scale;
    let linear = force_linear || max_w < threshold;
    let box_h = (non_neg(cx.line_height(TextStyle::Small))
        + non_neg(cx.line_height(TextStyle::Mono))
        + BOX_PAD_Y * 2.0
        + 2.0)
        .ceil();
    if linear {
        layout_linear(model, max_w, max_h, box_h)
    } else {
        layout_flow(model, max_w, max_h, box_h)
    }
}

fn flow_columns(max_w: f32) -> (f32, f32, [f32; 3]) {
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

fn layout_flow(model: &TxModel, max_w: f32, max_h: f32, box_h: f32) -> DiagramLayout {
    let (side_w, mid_w, [x0, x1, x2]) = flow_columns(max_w);
    let (in_count, in_over) = side_slots(model.inputs.len());
    let (out_count, out_over) = side_slots(model.outputs.len());
    let (in_h, out_h, tx_h) = (
        stack_height(in_count, box_h),
        stack_height(out_count, box_h),
        (box_h * 1.45).ceil(),
    );
    let content_h = in_h.max(out_h).max(tx_h);
    let total_h = (content_h + PAD * 2.0).min(max_h);
    let (in_y, tx_y, out_y) = (
        PAD + (content_h - in_h) * 0.5,
        PAD + (content_h - tx_h) * 0.5,
        PAD + (content_h - out_h) * 0.5,
    );
    DiagramLayout {
        size: Size::new(max_w, total_h),
        linear: false,
        inputs_group: Rect::new(x0, in_y, side_w, in_h),
        tx_group: Rect::new(x1, tx_y, mid_w, tx_h),
        outputs_group: Rect::new(x2, out_y, side_w, out_h),
        details_group: Rect::new(0.0, 0.0, max_w, total_h),
        input_rects: stack_rects(x0, in_y, side_w, box_h, in_count),
        input_overflow: in_over,
        output_rects: stack_rects(x2, out_y, side_w, box_h, out_count),
        output_overflow: out_over,
    }
}

fn layout_linear(model: &TxModel, max_w: f32, max_h: f32, box_h: f32) -> DiagramLayout {
    let w = (max_w - PAD * 2.0).max(0.0);
    let (in_count, in_over) = side_slots(model.inputs.len());
    let (out_count, out_over) = side_slots(model.outputs.len());
    let (in_h, tx_h, out_h) = (
        stack_height(in_count, box_h),
        (box_h * 1.35).ceil(),
        stack_height(out_count, box_h),
    );
    let y_tx = PAD + in_h + SECTION_GAP;
    let y_out = y_tx + tx_h + SECTION_GAP;
    let total_h = (y_out + out_h + PAD).min(max_h);
    DiagramLayout {
        size: Size::new(max_w, total_h),
        linear: true,
        inputs_group: Rect::new(PAD, PAD, w, in_h),
        tx_group: Rect::new(PAD, y_tx, w, tx_h),
        outputs_group: Rect::new(PAD, y_out, w, out_h),
        details_group: Rect::new(0.0, 0.0, max_w, total_h),
        input_rects: stack_rects(PAD, PAD, w, box_h, in_count),
        input_overflow: in_over,
        output_rects: stack_rects(PAD, y_out, w, box_h, out_count),
        output_overflow: out_over,
    }
}

fn side_slots(total: usize) -> (usize, usize) {
    let (shown, over) = visual_slot_count(total);
    ((shown + usize::from(over > 0)).max(1), over)
}

fn stack_height(count: usize, box_h: f32) -> f32 {
    count as f32 * box_h + count.saturating_sub(1) as f32 * BOX_GAP
}

fn stack_rects(x: f32, y0: f32, w: f32, box_h: f32, count: usize) -> Vec<Rect> {
    (0..count)
        .map(|i| Rect::new(x, y0 + i as f32 * (box_h + BOX_GAP), w, box_h))
        .collect()
}
