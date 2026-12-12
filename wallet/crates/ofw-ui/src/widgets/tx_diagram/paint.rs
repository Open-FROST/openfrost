//! This module paints [`super::TxDiagram`] cards, quadratic flow curves and linear reflow stacks.

use ofw_font::ellipsize;
use ofw_raster::{Color, Path};

use super::layout::DiagramLayout;
use super::model::{
    compute_fee, fee_display_line, input_box_lines, output_box_lines, tx_meta_line, TxFee, TxModel,
};
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widgets::icons::paint_warning_triangle;

const BOX_PAD_X: f32 = 8.0;
const BOX_PAD_Y: f32 = 5.0;
const CURVE_HALF_W: f32 = 0.85;
const WARN_ICON: f32 = 12.0;

pub(super) fn paint_diagram(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    if layout.size.is_empty() {
        return;
    }
    let bounds = Rect::from_origin_size(Point::ZERO, layout.size);
    cx.fill_rect(bounds, cx.theme().surface);
    cx.push_clip(bounds);
    if !layout.linear {
        paint_flow_connectors(cx, layout);
    }
    paint_inputs(cx, model, layout);
    paint_tx_center(cx, model, layout);
    paint_outputs(cx, model, layout);
    cx.pop_clip();
}

fn paint_flow_connectors(cx: &mut PaintCx, layout: &DiagramLayout) {
    let color = cx.theme().ink;
    let tx_mid_y = layout.tx_group.y + layout.tx_group.h * 0.5;
    let tx_left = Point::new(layout.tx_group.x, tx_mid_y);
    let tx_right = Point::new(layout.tx_group.right(), tx_mid_y);
    for rect in &layout.input_rects {
        let start = Point::new(rect.right(), rect.y + rect.h * 0.5);
        paint_curve_ribbon(cx, start, tx_left, color);
    }
    for rect in &layout.output_rects {
        let end = Point::new(rect.x, rect.y + rect.h * 0.5);
        paint_curve_ribbon(cx, tx_right, end, color);
    }
}

fn paint_curve_ribbon(cx: &mut PaintCx, p0: Point, p1: Point, color: Color) {
    if !p0.is_finite() || !p1.is_finite() {
        return;
    }
    let mx = (p0.x + p1.x) * 0.5;
    let my = (p0.y + p1.y) * 0.5;
    let hw = CURVE_HALF_W;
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

fn paint_inputs(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    let theme = *cx.theme();
    if model.inputs.is_empty() {
        if let Some(&rect) = layout.input_rects.first() {
            paint_box(
                cx,
                rect,
                "No inputs",
                "Amount unknown",
                theme.surface_alt,
                theme.line,
            );
        }
        return;
    }
    let shown = model.inputs.len().saturating_sub(layout.input_overflow);
    for (inp, &rect) in model.inputs.iter().take(shown).zip(&layout.input_rects) {
        let (title, amount) = input_box_lines(inp);
        paint_box(cx, rect, &title, &amount, theme.surface_alt, theme.line);
    }
    if layout.input_overflow > 0 {
        if let Some(&rect) = layout.input_rects.last() {
            let label = format!("+ {} more inputs", layout.input_overflow);
            paint_box(
                cx,
                rect,
                &label,
                "See linear details",
                theme.surface_alt,
                theme.line,
            );
        }
    }
}

fn paint_outputs(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    let theme = *cx.theme();
    if model.outputs.is_empty() {
        if let Some(&rect) = layout.output_rects.first() {
            paint_box(
                cx,
                rect,
                "No outputs",
                "0.00000000 BTC",
                theme.surface_alt,
                theme.line,
            );
        }
        return;
    }
    let shown = model.outputs.len().saturating_sub(layout.output_overflow);
    for (out, &rect) in model.outputs.iter().take(shown).zip(&layout.output_rects) {
        let (title, amount) = output_box_lines(out);
        let border = if out.is_inferred_change {
            theme.ink
        } else {
            theme.line
        };
        let fill = if out.is_inferred_change {
            theme.surface
        } else {
            theme.surface_alt
        };
        paint_box(cx, rect, &title, &amount, fill, border);
    }
    if layout.output_overflow > 0 {
        if let Some(&rect) = layout.output_rects.last() {
            let label = format!("+ {} more outputs", layout.output_overflow);
            paint_box(
                cx,
                rect,
                &label,
                "See linear details",
                theme.surface_alt,
                theme.line,
            );
        }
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
    let border = if warn { theme.wait } else { theme.ink };
    cx.fill_rounded_rect(rect, CORNER_RADIUS, theme.surface);
    cx.stroke_rect(rect, if warn { 2.0 } else { 1.5 }, border);
    let inner_w = (rect.w - BOX_PAD_X * 2.0).max(0.0);
    let mut y = rect.y + BOX_PAD_Y;
    let mut hx = rect.x + BOX_PAD_X;
    if warn {
        paint_warning_triangle(cx, Rect::new(hx, y + 1.0, WARN_ICON, WARN_ICON), theme.wait);
        hx += WARN_ICON + 5.0;
    }
    let head_w = (rect.right() - BOX_PAD_X - hx).max(0.0);
    y += draw_line(
        cx,
        Point::new(hx, y),
        head_w,
        "Transaction",
        TextStyle::Strong,
        theme.ink,
    );
    let fee_line = fee_display_line(fee, model.weight_wu);
    y += draw_line(
        cx,
        Point::new(rect.x + BOX_PAD_X, y),
        inner_w,
        &fee_line,
        TextStyle::Mono,
        theme.ink,
    );
    let meta = tx_meta_line(model);
    let _ = draw_line(
        cx,
        Point::new(rect.x + BOX_PAD_X, y),
        inner_w,
        &meta,
        TextStyle::Small,
        theme.muted_text,
    );
}

fn paint_box(cx: &mut PaintCx, rect: Rect, top: &str, bottom: &str, fill: Color, border: Color) {
    if rect.is_empty() {
        return;
    }
    let theme = *cx.theme();
    cx.fill_rounded_rect(rect, CORNER_RADIUS, fill);
    cx.stroke_rect(rect, 1.0, border);
    let inner_w = (rect.w - BOX_PAD_X * 2.0).max(0.0);
    let x = rect.x + BOX_PAD_X;
    let y = rect.y + BOX_PAD_Y;
    let h1 = draw_line(
        cx,
        Point::new(x, y),
        inner_w,
        top,
        TextStyle::Small,
        theme.muted_text,
    );
    let _ = draw_line(
        cx,
        Point::new(x, y + h1 + 1.0),
        inner_w,
        bottom,
        TextStyle::Mono,
        theme.ink,
    );
}

fn draw_line(
    cx: &mut PaintCx,
    at: Point,
    max_w: f32,
    text: &str,
    style: TextStyle,
    color: Color,
) -> f32 {
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let lh = font.line_metrics(pt).height();
    if max_w <= 0.0 {
        return lh;
    }
    let shown = ellipsize(font, text, pt, max_w);
    if !shown.is_empty() {
        cx.draw_text(&shown, at, style, color);
    }
    lh
}
