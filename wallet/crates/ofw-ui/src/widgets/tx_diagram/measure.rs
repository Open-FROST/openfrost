//! This module measures flow column fit, exact wrapped card heights and visual warning lines for
//! [`super::TxDiagram`].

use super::model::{
    compute_fee, fee_display_parts, input_box_lines, output_box_lines, BoxLines, TxModel,
};
use super::paint_text::{measure_wrapped_height, wrap_warnings, BOX_PAD_X, BOX_PAD_Y};
use crate::geometry::non_neg;
use crate::theme::TextStyle;
use crate::widget::LayoutCx;

const LINEAR_THRESHOLD_BASE: f32 = 520.0;
pub(super) const PAD: f32 = 12.0;
pub(super) const COL_GAP: f32 = 34.0;
pub(super) const BOX_GAP: f32 = 8.0;

pub(super) struct PageSpec {
    pub(super) page: usize,
    pub(super) pages: usize,
    pub(super) in_slice: (usize, usize, usize),
    pub(super) out_slice: (usize, usize, usize),
}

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
    let (is, in_n, _) = ps.in_slice;
    for inp in &model.inputs[is..is + in_n] {
        let w = non_neg(
            cx.measure_line(&input_box_lines(inp).amount, TextStyle::Mono)
                .w,
        );
        widest = widest.max(w);
    }
    let (os, out_n, _) = ps.out_slice;
    for out in &model.outputs[os..os + out_n] {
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
    inner: f32,
) -> (Vec<f32>, Vec<f32>) {
    let (is, in_n, in_over) = ps.in_slice;
    let (os, out_n, out_over) = ps.out_slice;
    let in_hs = side_box_heights(
        cx,
        model.inputs[is..is + in_n].iter().map(input_box_lines),
        in_over,
        inner,
    );
    let out_hs = side_box_heights(
        cx,
        model.outputs[os..os + out_n].iter().map(output_box_lines),
        out_over,
        inner,
    );
    (in_hs, out_hs)
}

pub(super) fn measure_tx_card(model: &TxModel, cx: &LayoutCx, box_w: f32) -> (f32, Vec<String>) {
    let inner_w = (box_w - BOX_PAD_X * 2.0).max(1.0);
    let strong = non_neg(cx.line_height(TextStyle::Strong));
    let small = non_neg(cx.line_height(TextStyle::Small));
    let fee = compute_fee(&model.inputs, &model.outputs);
    let (fee_line, rate_line) = fee_display_parts(fee, model.weight_wu);
    let mut h = strong + measure_wrapped_height(cx, &fee_line, TextStyle::Mono, inner_w);
    if let Some(rate) = rate_line {
        h += measure_wrapped_height(cx, &rate, TextStyle::Mono, inner_w);
    }
    h += small;
    let warn_lines = wrap_warnings(cx, &model.warnings, inner_w);
    if !warn_lines.is_empty() {
        h += 4.0 + warn_lines.len() as f32 * small;
    }
    ((h + BOX_PAD_Y * 2.0 + 4.0).ceil(), warn_lines)
}

fn measure_box_h(cx: &LayoutCx, lines: &BoxLines, inner_w: f32) -> f32 {
    let small = non_neg(cx.line_height(TextStyle::Small));
    let tag_h = if lines.tag.is_some() {
        small + 1.0
    } else {
        0.0
    };
    let amt_h = measure_wrapped_height(cx, &lines.amount, TextStyle::Mono, inner_w);
    (small + 1.0 + tag_h + amt_h + BOX_PAD_Y * 2.0 + 1.0).ceil()
}

fn side_box_heights(
    cx: &LayoutCx,
    items: impl Iterator<Item = BoxLines>,
    over: usize,
    inner_w: f32,
) -> Vec<f32> {
    let mut hs: Vec<f32> = items.map(|l| measure_box_h(cx, &l, inner_w)).collect();
    if hs.is_empty() {
        let empty = BoxLines {
            primary: "None".into(),
            tag: None,
            amount: "0.00000000 BTC".into(),
        };
        hs.push(measure_box_h(cx, &empty, inner_w));
    } else if over > 0 {
        let pager = BoxLines {
            primary: "+ more".into(),
            tag: None,
            amount: "Page 1 of 2 · Next".into(),
        };
        hs.push(measure_box_h(cx, &pager, inner_w));
    }
    hs
}
