//! This module computes 3-column flow and scrollable vertical linear geometry for
//! [`super::TxDiagram`], wrapping exact amounts and warnings in narrow viewports.

use super::measure::{
    fits_flow_mode, flow_columns, measure_sides, measure_tx_card, PageSpec, BOX_GAP, PAD,
};
use super::model::{visual_page_count, visual_page_slice, TxModel};
use super::paint_text::BOX_PAD_X;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::widget::LayoutCx;

const SECTION_GAP: f32 = 10.0;

#[derive(Clone, Debug, Default)]
pub(super) struct DiagramLayout {
    pub(super) size: Size,
    pub(super) content_h: f32,
    pub(super) scroll_y: f32,
    pub(super) linear: bool,
    pub(super) visual_page: usize,
    pub(super) visual_pages: usize,
    pub(super) inputs_group: Rect,
    pub(super) tx_group: Rect,
    pub(super) outputs_group: Rect,
    pub(super) details_group: Rect,
    pub(super) input_rects: Vec<Rect>,
    pub(super) in_start: usize,
    pub(super) in_shown: usize,
    pub(super) input_overflow: usize,
    pub(super) in_pager_rect: Option<Rect>,
    pub(super) output_rects: Vec<Rect>,
    pub(super) out_start: usize,
    pub(super) out_shown: usize,
    pub(super) output_overflow: usize,
    pub(super) out_pager_rect: Option<Rect>,
    pub(super) warning_lines: Vec<String>,
}

impl DiagramLayout {
    pub(super) fn max_scroll(&self) -> f32 {
        (self.content_h - self.size.h).max(0.0)
    }
}

pub(super) fn compute_layout(
    model: &TxModel,
    cx: &LayoutCx,
    max: Size,
    force_linear: bool,
    scroll_y: f32,
    visual_page: usize,
) -> DiagramLayout {
    let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
    if max_w <= 0.0 || max_h <= 0.0 {
        return DiagramLayout::default();
    }
    let pages = visual_page_count(model);
    let page = visual_page % pages;
    let ps = PageSpec {
        page,
        pages,
        in_slice: visual_page_slice(model.inputs.len(), page),
        out_slice: visual_page_slice(model.outputs.len(), page),
    };
    let linear = force_linear || !fits_flow_mode(model, cx, max_w, &ps);
    let mut layout = if linear {
        layout_linear(model, cx, max_w, max_h, &ps)
    } else {
        layout_flow(model, cx, max_w, max_h, &ps)
    };
    let clamped = scroll_y.clamp(0.0, layout.max_scroll());
    shift_layout(&mut layout, clamped);
    layout
}

fn stack_var_rects(x: f32, y0: f32, w: f32, heights: &[f32]) -> (Vec<Rect>, f32) {
    let mut rects = Vec::with_capacity(heights.len());
    let mut y = y0;
    for (i, &h) in heights.iter().enumerate() {
        if i > 0 {
            y += BOX_GAP;
        }
        rects.push(Rect::new(x, y, w, h));
        y += h;
    }
    (rects, (y - y0).max(0.0))
}

fn layout_flow(
    model: &TxModel,
    cx: &LayoutCx,
    max_w: f32,
    max_h: f32,
    ps: &PageSpec,
) -> DiagramLayout {
    let (side_w, mid_w, [x0, x1, x2]) = flow_columns(max_w);
    let (in_hs, out_hs) = measure_sides(model, cx, ps, (side_w - BOX_PAD_X * 2.0).max(1.0));
    let (tx_h, warns) = measure_tx_card(model, cx, mid_w);
    let (in_h, out_h) = (var_total_h(&in_hs), var_total_h(&out_hs));
    let inner_h = in_h.max(out_h).max(tx_h);
    let content_h = inner_h + PAD * 2.0;
    let [iy, ty, oy] = [in_h, tx_h, out_h].map(|h| PAD + (inner_h - h) * 0.5);
    let groups = [
        Rect::new(x0, iy, side_w, in_h),
        Rect::new(x1, ty, mid_w, tx_h),
        Rect::new(x2, oy, side_w, out_h),
    ];
    let in_r = stack_var_rects(x0, iy, side_w, &in_hs).0;
    let out_r = stack_var_rects(x2, oy, side_w, &out_hs).0;
    let sz = Size::new(max_w, content_h.min(max_h));
    finish_layout(sz, content_h, false, ps, groups, (in_r, out_r, warns))
}

fn layout_linear(
    model: &TxModel,
    cx: &LayoutCx,
    max_w: f32,
    max_h: f32,
    ps: &PageSpec,
) -> DiagramLayout {
    let w = (max_w - PAD * 2.0).max(0.0);
    let (in_hs, out_hs) = measure_sides(model, cx, ps, (w - BOX_PAD_X * 2.0).max(1.0));
    let (tx_h, warning_lines) = measure_tx_card(model, cx, w);
    let (input_rects, in_h) = stack_var_rects(PAD, PAD, w, &in_hs);
    let y_tx = PAD + in_h + SECTION_GAP;
    let y_out = y_tx + tx_h + SECTION_GAP;
    let (output_rects, out_h) = stack_var_rects(PAD, y_out, w, &out_hs);
    let content_h = y_out + out_h + PAD;
    let groups = [
        Rect::new(PAD, PAD, w, in_h),
        Rect::new(PAD, y_tx, w, tx_h),
        Rect::new(PAD, y_out, w, out_h),
    ];
    finish_layout(
        Size::new(max_w, content_h.min(max_h)),
        content_h,
        true,
        ps,
        groups,
        (input_rects, output_rects, warning_lines),
    )
}

fn finish_layout(
    size: Size,
    content_h: f32,
    linear: bool,
    ps: &PageSpec,
    groups: [Rect; 3],
    parts: (Vec<Rect>, Vec<Rect>, Vec<String>),
) -> DiagramLayout {
    let mut out = DiagramLayout {
        size,
        content_h,
        linear,
        inputs_group: groups[0],
        tx_group: groups[1],
        outputs_group: groups[2],
        details_group: Rect::new(0.0, 0.0, size.w, size.h),
        warning_lines: parts.2,
        ..DiagramLayout::default()
    };
    apply_page_rects(&mut out, ps, parts.0, parts.1);
    out
}

fn apply_page_rects(
    out: &mut DiagramLayout,
    ps: &PageSpec,
    input_rects: Vec<Rect>,
    output_rects: Vec<Rect>,
) {
    out.visual_page = ps.page;
    out.visual_pages = ps.pages;
    out.in_pager_rect = (ps.in_slice.2 > 0)
        .then(|| input_rects.last().copied())
        .flatten();
    out.out_pager_rect = (ps.out_slice.2 > 0)
        .then(|| output_rects.last().copied())
        .flatten();
    (out.in_start, out.in_shown, out.input_overflow) = ps.in_slice;
    (out.out_start, out.out_shown, out.output_overflow) = ps.out_slice;
    out.input_rects = input_rects;
    out.output_rects = output_rects;
}

fn var_total_h(hs: &[f32]) -> f32 {
    hs.iter().sum::<f32>() + hs.len().saturating_sub(1) as f32 * BOX_GAP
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
    layout.in_pager_rect = layout.in_pager_rect.map(|r| r.translate(d));
    layout.out_pager_rect = layout.out_pager_rect.map(|r| r.translate(d));
    for r in &mut layout.input_rects {
        *r = r.translate(d);
    }
    for r in &mut layout.output_rects {
        *r = r.translate(d);
    }
}
