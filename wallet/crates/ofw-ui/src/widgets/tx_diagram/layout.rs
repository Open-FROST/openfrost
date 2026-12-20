//! This module computes 3-column flow and scrollable vertical linear geometry for
//! [`super::TxDiagram`], wrapping exact amounts and warnings in narrow viewports.

use super::measure::{
    fits_flow_mode, flow_columns, measure_sides, measure_tx_card, target_pad, TxCard, BOX_GAP, PAD,
};
use super::model::TxModel;
use super::pages::PageSpec;
use super::side_box::SideBox;
use crate::geometry::{non_neg, Point, Rect, Size};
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
    pub(super) inputs: Vec<SideBox>,
    pub(super) in_pager_rect: Option<Rect>,
    pub(super) outputs: Vec<SideBox>,
    pub(super) out_pager_rect: Option<Rect>,
    pub(super) card: TxCard,
}

/// Use the same window-space edge rounding as PaintCx::push_clip. A narrow
/// strip can gain or lose its last pixel when the diagram moves.
pub(super) fn painted_bounds(rect: Rect, scale: f32) -> Rect {
    let pixels = rect.to_device(scale);
    if pixels.w > 0.0 && pixels.h > 0.0 {
        rect
    } else {
        Rect::new(rect.x, rect.y, 0.0, 0.0)
    }
}

impl DiagramLayout {
    pub(super) fn max_scroll(&self) -> f32 {
        (self.content_h - self.size.h).max(0.0)
    }

    /// `pager_slots` gives the rect of each pager by its purpose: the input side's last box, the
    /// output side's last box and the row around the warning pager's label, `None` where the page
    /// paints no such pager.
    pub(super) fn pager_slots(&self, origin: Point) -> [Option<Rect>; 3] {
        let note = self.card.note.as_ref().map(|n| {
            let pad = target_pad(n.rect.h);
            Rect::new(n.rect.x, n.rect.y - pad, n.rect.w, n.rect.h + 2.0 * pad)
        });
        [self.in_pager_rect, self.out_pager_rect, note].map(|slot| {
            slot.filter(|rect| !painted_bounds(rect.translate(origin), self.card.scale).is_empty())
        })
    }

    pub(super) fn hits_pager(&self, at: Point, origin: Point) -> bool {
        self.pager_slots(origin)
            .into_iter()
            .flatten()
            .any(|rect| rect.contains(at))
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
    layout
}

fn stack_boxes(x: f32, y0: f32, boxes: &mut [SideBox]) -> f32 {
    let mut y = y0;
    for (i, item) in boxes.iter_mut().enumerate() {
        if i > 0 {
            y += BOX_GAP;
        }
        item.rect.x = x;
        item.rect.y = y;
        y += item.rect.h;
    }
    (y - y0).max(0.0)
}

fn layout_flow(
    model: &TxModel,
    cx: &LayoutCx,
    max_w: f32,
    max_h: f32,
    ps: &PageSpec,
) -> DiagramLayout {
    let (side_w, mid_w, [x0, x1, x2]) = flow_columns(max_w);
    let (mut inputs, mut outputs) = measure_sides(model, cx, ps, side_w);
    let card = measure_tx_card(model, cx, mid_w, ps);
    let (in_h, out_h, tx_h) = (total_h(&inputs), total_h(&outputs), card.h);
    let inner_h = in_h.max(out_h).max(tx_h);
    let content_h = inner_h + PAD * 2.0;
    let [iy, ty, oy] = [in_h, tx_h, out_h].map(|h| PAD + (inner_h - h) * 0.5);
    let groups = [
        Rect::new(x0, iy, side_w, in_h),
        Rect::new(x1, ty, mid_w, tx_h),
        Rect::new(x2, oy, side_w, out_h),
    ];
    stack_boxes(x0, iy, &mut inputs);
    stack_boxes(x2, oy, &mut outputs);
    let sz = Size::new(max_w, content_h.min(max_h));
    finish_layout(sz, content_h, false, ps, groups, (inputs, outputs, card))
}

fn layout_linear(
    model: &TxModel,
    cx: &LayoutCx,
    max_w: f32,
    max_h: f32,
    ps: &PageSpec,
) -> DiagramLayout {
    let w = (max_w - PAD * 2.0).max(0.0);
    let (mut inputs, mut outputs) = measure_sides(model, cx, ps, w);
    let card = measure_tx_card(model, cx, w, ps);
    let tx_h = card.h;
    let in_h = stack_boxes(PAD, PAD, &mut inputs);
    let y_tx = PAD + in_h + SECTION_GAP;
    let y_out = y_tx + tx_h + SECTION_GAP;
    let out_h = stack_boxes(PAD, y_out, &mut outputs);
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
        (inputs, outputs, card),
    )
}

fn pager(paged: bool, boxes: &[SideBox]) -> Option<Rect> {
    let rect = boxes.last()?.rect;
    (paged && !rect.is_empty()).then_some(rect)
}

fn finish_layout(
    size: Size,
    content_h: f32,
    linear: bool,
    ps: &PageSpec,
    groups: [Rect; 3],
    (inputs, outputs, mut card): (Vec<SideBox>, Vec<SideBox>, TxCard),
) -> DiagramLayout {
    card.translate(groups[1].origin());
    DiagramLayout {
        size,
        content_h,
        linear,
        spec: *ps,
        inputs_group: groups[0],
        tx_group: groups[1],
        outputs_group: groups[2],
        details_group: Rect::new(0.0, 0.0, size.w, size.h),
        in_pager_rect: pager(ps.inputs.paged, &inputs),
        out_pager_rect: pager(ps.outputs.paged, &outputs),
        inputs,
        outputs,
        card,
        scroll_y: 0.0,
    }
}

fn total_h(boxes: &[SideBox]) -> f32 {
    boxes.iter().map(|item| item.rect.h).sum::<f32>()
        + boxes.len().saturating_sub(1) as f32 * BOX_GAP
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
    for item in layout.inputs.iter_mut().chain(&mut layout.outputs) {
        item.rect = item.rect.translate(d);
    }
    layout.card.translate(d);
}
