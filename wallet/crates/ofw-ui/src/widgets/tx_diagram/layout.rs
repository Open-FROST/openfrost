//! This module computes 3-column flow and scrollable vertical linear geometry for
//! [`super::TxDiagram`], wrapping exact amounts and warnings in narrow viewports.

use super::measure::{
    fits_flow_mode, flow_columns, measure_sides, measure_tx_card, target_pad, TxCard, BOX_GAP, PAD,
};
use super::model::TxModel;
use super::pages::PageSpec;
use super::paint_text::BOX_PAD_X;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::theme::TextStyle;
use crate::widget::LayoutCx;

const SECTION_GAP: f32 = 10.0;

/// `DiagramLayout` holds the geometry of one page of the diagram, shifted by the scroll offset.
#[derive(Clone, Debug, Default)]
pub(super) struct DiagramLayout {
    pub(super) size: Size,
    pub(super) content_h: f32,
    pub(super) scroll_y: f32,
    pub(super) linear: bool,
    pub(super) spec: PageSpec,
    pub(super) inputs_group: Rect,
    pub(super) tx_group: Rect,
    pub(super) outputs_group: Rect,
    pub(super) details_group: Rect,
    pub(super) input_rects: Vec<Rect>,
    pub(super) in_pager_rect: Option<Rect>,
    pub(super) output_rects: Vec<Rect>,
    pub(super) out_pager_rect: Option<Rect>,
    pub(super) card: TxCard,
    /// This height is one line of small text, the line each box paints its primary text on.
    pub(super) small_h: f32,
}

impl DiagramLayout {
    pub(super) fn max_scroll(&self) -> f32 {
        (self.content_h - self.size.h).max(0.0)
    }

    /// `pager_slots` gives the rect of each pager by its purpose: the input side's last box, the
    /// output side's last box and the row around the warning pager's label, `None` where the page
    /// paints no such pager.
    pub(super) fn pager_slots(&self) -> [Option<Rect>; 3] {
        let note = self.card.note.as_ref().map(|n| {
            let pad = target_pad(n.rect.h);
            Rect::new(n.rect.x, n.rect.y - pad, n.rect.w, n.rect.h + 2.0 * pad)
        });
        [self.in_pager_rect, self.out_pager_rect, note]
    }

    /// `pager_rects` lists the rects that turn the page.
    pub(super) fn pager_rects(&self) -> impl Iterator<Item = Rect> {
        self.pager_slots().into_iter().flatten()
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
    let ps = PageSpec::new(model, visual_page);
    let linear = force_linear || !fits_flow_mode(model, cx, max_w, &ps);
    let mut layout = if linear {
        layout_linear(model, cx, max_w, max_h, &ps)
    } else {
        layout_flow(model, cx, max_w, max_h, &ps)
    };
    let clamped = scroll_y.clamp(0.0, layout.max_scroll());
    shift_layout(&mut layout, clamped);
    layout.small_h = non_neg(cx.line_height(TextStyle::Small));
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
    let card = measure_tx_card(model, cx, mid_w, ps);
    let (in_h, out_h, tx_h) = (var_total_h(&in_hs), var_total_h(&out_hs), card.h);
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
    finish_layout(sz, content_h, false, ps, groups, (in_r, out_r, card))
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
    let card = measure_tx_card(model, cx, w, ps);
    let tx_h = card.h;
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
        (input_rects, output_rects, card),
    )
}

fn finish_layout(
    size: Size,
    content_h: f32,
    linear: bool,
    ps: &PageSpec,
    groups: [Rect; 3],
    (input_rects, output_rects, mut card): (Vec<Rect>, Vec<Rect>, TxCard),
) -> DiagramLayout {
    card.translate(groups[1].origin());
    let pager = |paged: bool, rects: &[Rect]| rects.last().copied().filter(|_| paged);
    DiagramLayout {
        size,
        content_h,
        linear,
        spec: *ps,
        inputs_group: groups[0],
        tx_group: groups[1],
        outputs_group: groups[2],
        details_group: Rect::new(0.0, 0.0, size.w, size.h),
        in_pager_rect: pager(ps.inputs.paged, &input_rects),
        out_pager_rect: pager(ps.outputs.paged, &output_rects),
        input_rects,
        output_rects,
        card,
        scroll_y: 0.0,
        small_h: 0.0,
    }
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
    layout.card.translate(d);
}
