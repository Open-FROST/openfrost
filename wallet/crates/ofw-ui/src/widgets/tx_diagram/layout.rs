//! This module computes 3-column flow and scrollable vertical linear geometry for
//! [`super::TxDiagram`], checking exact amount and fee widths before picking flow mode.

use super::model::{
    compute_fee, fee_display_parts, input_box_lines, output_box_lines, TxModel,
    MAX_VISUAL_FLOW_NODES,
};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::theme::TextStyle;
use crate::widget::LayoutCx;

const LINEAR_THRESHOLD_BASE: f32 = 520.0;
pub(super) const PAD: f32 = 12.0;
const COL_GAP: f32 = 34.0;
const BOX_GAP: f32 = 8.0;
const BOX_PAD_X: f32 = 8.0;
const BOX_PAD_Y: f32 = 5.0;
const SECTION_GAP: f32 = 10.0;

#[derive(Clone, Debug, Default)]
pub(super) struct DiagramLayout {
    pub(super) size: Size,
    pub(super) content_h: f32,
    pub(super) scroll_y: f32,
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

impl DiagramLayout {
    pub(super) fn max_scroll(&self) -> f32 {
        (self.content_h - self.size.h).max(0.0)
    }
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
    scroll_y: f32,
) -> DiagramLayout {
    let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
    if max_w <= 0.0 || max_h <= 0.0 {
        return DiagramLayout::default();
    }
    let linear = force_linear || !fits_flow_mode(model, cx, max_w);
    let metrics = BoxMetrics::measure(model, cx);
    let mut layout = if linear {
        layout_linear(model, max_w, max_h, metrics)
    } else {
        layout_flow(model, max_w, max_h, metrics)
    };
    let clamped = scroll_y.clamp(0.0, layout.max_scroll());
    shift_layout(&mut layout, clamped);
    layout
}

#[derive(Clone, Copy)]
struct BoxMetrics {
    in_h: f32,
    out_h: f32,
    tx_h: f32,
}

impl BoxMetrics {
    fn measure(model: &TxModel, cx: &LayoutCx) -> BoxMetrics {
        let small = non_neg(cx.line_height(TextStyle::Small));
        let mono = non_neg(cx.line_height(TextStyle::Mono));
        let strong = non_neg(cx.line_height(TextStyle::Strong));
        let in_tag = model
            .inputs
            .iter()
            .take(MAX_VISUAL_FLOW_NODES)
            .any(|i| input_box_lines(i).tag.is_some());
        let out_tag = model
            .outputs
            .iter()
            .take(MAX_VISUAL_FLOW_NODES)
            .any(|o| output_box_lines(o).tag.is_some());
        let in_h =
            (small + mono + if in_tag { small + 1.0 } else { 0.0 } + BOX_PAD_Y * 2.0 + 2.0).ceil();
        let out_h =
            (small + mono + if out_tag { small + 1.0 } else { 0.0 } + BOX_PAD_Y * 2.0 + 2.0).ceil();
        let fee = compute_fee(&model.inputs, &model.outputs);
        let (_, rate) = fee_display_parts(fee, model.weight_wu);
        let tx_h = (strong
            + mono
            + if rate.is_some() { mono } else { 0.0 }
            + small
            + BOX_PAD_Y * 2.0
            + 4.0)
            .ceil();
        BoxMetrics { in_h, out_h, tx_h }
    }
}

fn fits_flow_mode(model: &TxModel, cx: &LayoutCx, max_w: f32) -> bool {
    if max_w < LINEAR_THRESHOLD_BASE * cx.theme().text_scale {
        return false;
    }
    let (side_w, mid_w, _) = flow_columns(max_w);
    let side_inner = (side_w - BOX_PAD_X * 2.0).max(0.0);
    let mid_inner = (mid_w - BOX_PAD_X * 2.0).max(0.0);
    let max_side = longest_side_amount_w(model, cx);
    let fee = compute_fee(&model.inputs, &model.outputs);
    let (fee_line, rate_line) = fee_display_parts(fee, model.weight_wu);
    let fee_w = non_neg(cx.measure_line(&fee_line, TextStyle::Mono).w);
    let rate_w = rate_line
        .as_deref()
        .map_or(0.0, |r| non_neg(cx.measure_line(r, TextStyle::Mono).w));
    max_side <= side_inner && fee_w.max(rate_w) <= mid_inner
}

fn longest_side_amount_w(model: &TxModel, cx: &LayoutCx) -> f32 {
    let mut widest = 0.0_f32;
    for inp in model.inputs.iter().take(MAX_VISUAL_FLOW_NODES) {
        let w = non_neg(
            cx.measure_line(&input_box_lines(inp).amount, TextStyle::Mono)
                .w,
        );
        widest = widest.max(w);
    }
    for out in model.outputs.iter().take(MAX_VISUAL_FLOW_NODES) {
        let w = non_neg(
            cx.measure_line(&output_box_lines(out).amount, TextStyle::Mono)
                .w,
        );
        widest = widest.max(w);
    }
    widest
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

fn layout_flow(model: &TxModel, max_w: f32, max_h: f32, m: BoxMetrics) -> DiagramLayout {
    let (side_w, mid_w, [x0, x1, x2]) = flow_columns(max_w);
    let ((in_n, in_over), (out_n, out_over)) = (
        side_slots(model.inputs.len()),
        side_slots(model.outputs.len()),
    );
    let (in_h, out_h) = (stack_height(in_n, m.in_h), stack_height(out_n, m.out_h));
    let inner_h = in_h.max(out_h).max(m.tx_h);
    let content_h = inner_h + PAD * 2.0;
    let total_h = content_h.min(max_h);
    let (iy, ty, oy) = (
        PAD + (inner_h - in_h) * 0.5,
        PAD + (inner_h - m.tx_h) * 0.5,
        PAD + (inner_h - out_h) * 0.5,
    );
    DiagramLayout {
        size: Size::new(max_w, total_h),
        content_h,
        scroll_y: 0.0,
        linear: false,
        inputs_group: Rect::new(x0, iy, side_w, in_h),
        tx_group: Rect::new(x1, ty, mid_w, m.tx_h),
        outputs_group: Rect::new(x2, oy, side_w, out_h),
        details_group: Rect::new(0.0, 0.0, max_w, total_h),
        input_rects: stack_rects(x0, iy, side_w, m.in_h, in_n),
        input_overflow: in_over,
        output_rects: stack_rects(x2, oy, side_w, m.out_h, out_n),
        output_overflow: out_over,
    }
}

fn layout_linear(model: &TxModel, max_w: f32, max_h: f32, m: BoxMetrics) -> DiagramLayout {
    let w = (max_w - PAD * 2.0).max(0.0);
    let (in_count, in_over) = side_slots(model.inputs.len());
    let (out_count, out_over) = side_slots(model.outputs.len());
    let (in_h, out_h) = (
        stack_height(in_count, m.in_h),
        stack_height(out_count, m.out_h),
    );
    let y_tx = PAD + in_h + SECTION_GAP;
    let y_out = y_tx + m.tx_h + SECTION_GAP;
    let content_h = y_out + out_h + PAD;
    let total_h = content_h.min(max_h);
    DiagramLayout {
        size: Size::new(max_w, total_h),
        content_h,
        scroll_y: 0.0,
        linear: true,
        inputs_group: Rect::new(PAD, PAD, w, in_h),
        tx_group: Rect::new(PAD, y_tx, w, m.tx_h),
        outputs_group: Rect::new(PAD, y_out, w, out_h),
        details_group: Rect::new(0.0, 0.0, max_w, total_h),
        input_rects: stack_rects(PAD, PAD, w, m.in_h, in_count),
        input_overflow: in_over,
        output_rects: stack_rects(PAD, y_out, w, m.out_h, out_count),
        output_overflow: out_over,
    }
}

fn shift_layout(layout: &mut DiagramLayout, scroll_y: f32) {
    layout.scroll_y = scroll_y;
    if scroll_y == 0.0 {
        return;
    }
    let d = Point::new(0.0, -scroll_y);
    layout.inputs_group = layout.inputs_group.translate(d);
    layout.tx_group = layout.tx_group.translate(d);
    layout.outputs_group = layout.outputs_group.translate(d);
    for r in &mut layout.input_rects {
        *r = r.translate(d);
    }
    for r in &mut layout.output_rects {
        *r = r.translate(d);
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
