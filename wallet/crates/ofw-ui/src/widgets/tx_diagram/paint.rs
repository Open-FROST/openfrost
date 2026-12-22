//! This module paints [`super::TxDiagram`] cards, quadratic flow curves and linear reflow stacks.

use ofw_raster::{Color, Path};

use super::layout::DiagramLayout;
use super::measure::TxCard;
use super::model::{compute_fee, fee_display_parts, tx_meta_line, TxFee, TxModel};
use super::paint_text::{draw_amount, draw_line, paint_box, BOX_PAD_X, BOX_PAD_Y};
use crate::access::NodeId;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{
    FocusRingStyle, TextStyle, CORNER_RADIUS, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH,
};
use crate::widgets::icons::paint_warning_triangle;

const CURVE_HALF_W: f32 = 0.85;
const WARN_ICON: f32 = 12.0;

pub(super) fn paint_diagram(
    cx: &mut PaintCx,
    widget_id: NodeId,
    model: &TxModel,
    layout: &DiagramLayout,
) {
    if layout.size.is_empty() {
        return;
    }
    let bounds = Rect::from_origin_size(Point::ZERO, layout.size);
    cx.fill_rect(bounds, cx.theme().surface);
    cx.push_clip(bounds);
    if !layout.linear {
        paint_flow_connectors(cx, layout);
    }
    paint_inputs(cx, layout);
    paint_tx_center(cx, model, layout);
    paint_outputs(cx, model, layout);
    cx.pop_clip();
    if cx.is_focused(widget_id) {
        let inset = bounds.inset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH);
        cx.record_focus_rect(
            if inset.is_empty() { bounds } else { inset },
            FocusRingStyle::Default,
        );
    }
}

fn paint_flow_connectors(cx: &mut PaintCx, layout: &DiagramLayout) {
    let color = cx.theme().ink;
    let tx_mid_y = layout.tx_group.y + layout.tx_group.h * 0.5;
    let tx_left = Point::new(layout.tx_group.x, tx_mid_y);
    let tx_right = Point::new(layout.tx_group.right(), tx_mid_y);
    for item in &layout.inputs {
        let rect = item.rect;
        let start = Point::new(rect.right(), rect.y + rect.h * 0.5);
        paint_curve_ribbon(cx, start, tx_left, color);
    }
    for item in &layout.outputs {
        let rect = item.rect;
        let end = Point::new(rect.x, rect.y + rect.h * 0.5);
        paint_curve_ribbon(cx, tx_right, end, color);
    }
}

fn paint_curve_ribbon(cx: &mut PaintCx, p0: Point, p1: Point, color: Color) {
    if !p0.is_finite() || !p1.is_finite() {
        return;
    }
    let (mx, my, hw) = ((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5, CURVE_HALF_W);
    let mut path = Path::new();
    path.move_to(p0.x, p0.y - hw)
        .quad_to(mx, p0.y - hw, mx, my - hw)
        .quad_to(mx, p1.y - hw, p1.x, p1.y - hw)
        .line_to(p1.x, p1.y + hw)
        .quad_to(mx, p1.y + hw, mx, my + hw)
        .quad_to(mx, p0.y + hw, p0.x, p0.y + hw)
        .close();
    cx.fill_path(&path, color);
}

fn paint_inputs(cx: &mut PaintCx, layout: &DiagramLayout) {
    let theme = *cx.theme();
    for item in &layout.inputs {
        let border = if item.lines.is_label {
            theme.ink
        } else {
            theme.line
        };
        paint_box(cx, item, theme.surface_alt, border);
    }
}

fn paint_outputs(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    let theme = *cx.theme();
    let Some(slice) = layout.spec.outputs.shown_of(&model.outputs) else {
        return;
    };
    for (i, item) in layout.outputs.iter().enumerate() {
        let (fill, border) = if item.lines.is_label {
            (theme.surface_alt, theme.ink)
        } else if slice.get(i).is_some_and(|out| out.is_inferred_change) {
            (theme.surface, theme.ink)
        } else {
            (theme.surface_alt, theme.line)
        };
        paint_box(cx, item, fill, border);
    }
}

fn paint_tx_center(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    let rect = layout.tx_group;
    if rect.is_empty() {
        return;
    }
    let theme = *cx.theme();
    let fee = compute_fee(&model.inputs, &model.outputs);
    let warn = !model.warnings.is_empty() || !matches!(fee, TxFee::Known(_));
    cx.fill_rounded_rect(rect, CORNER_RADIUS, theme.surface);
    let (w, col) = if warn {
        (2.0, theme.wait)
    } else {
        (1.5, theme.ink)
    };
    cx.stroke_rect(rect, w, col);
    let width = (rect.w - BOX_PAD_X * 2.0).max(0.0);
    if width == 0.0 {
        return;
    }
    let inner = Rect::new(rect.x + BOX_PAD_X, rect.y, width, rect.h);
    cx.push_clip(inner);
    let top = rect.y + BOX_PAD_Y;
    let y = top + paint_tx_heading(cx, inner, top, warn);
    paint_tx_body(cx, inner, y, fee, model);
    paint_warnings(cx, &layout.card);
    cx.pop_clip();
}

fn paint_tx_body(cx: &mut PaintCx, rect: Rect, mut y: f32, fee: TxFee, model: &TxModel) {
    let (theme, x, w) = (*cx.theme(), rect.x, rect.w);
    let (fee_line, rate_line) = fee_display_parts(fee, model.weight_wu);
    let small = TextStyle::Small;
    y += draw_amount(cx, Point::new(x, y), w, &fee_line, theme.ink);
    if let Some(rate) = rate_line {
        y += draw_amount(cx, Point::new(x, y), w, &rate, theme.ink);
    }
    let meta = tx_meta_line(model);
    let _ = draw_line(cx, Point::new(x, y), w, &meta, small, theme.muted_text);
}

/// `paint_warnings` paints the page's warnings and the warning pager at the rects layout gave.
fn paint_warnings(cx: &mut PaintCx, card: &TxCard) {
    let (ink, small) = (cx.theme().ink, TextStyle::Small);
    for block in card.warnings.iter().chain(&card.note) {
        // Layout sized each block from its line count, so its height gives the line height.
        let lh = block.rect.h / block.lines.len().max(1) as f32;
        for (i, line) in block.lines.iter().enumerate() {
            let at = Point::new(block.rect.x, block.rect.y + i as f32 * lh);
            cx.draw_text(line, at, small, ink);
        }
    }
}

fn paint_tx_heading(cx: &mut PaintCx, rect: Rect, y: f32, warn: bool) -> f32 {
    let theme = *cx.theme();
    let mut hx = rect.x;
    let pt = theme.font_size(TextStyle::Strong);
    let lh = cx
        .fonts()
        .for_style(TextStyle::Strong)
        .line_metrics(pt)
        .height();
    if warn {
        let icon = (WARN_ICON * theme.text_scale).min(lh);
        let iy = y + (lh - icon).max(0.0) * 0.5;
        paint_warning_triangle(cx, Rect::new(hx, iy, icon, icon), theme.wait);
        hx += icon + 6.0;
    }
    let head_w = (rect.right() - hx).max(0.0);
    draw_line(
        cx,
        Point::new(hx, y),
        head_w,
        "Transaction",
        TextStyle::Strong,
        theme.ink,
    )
}
