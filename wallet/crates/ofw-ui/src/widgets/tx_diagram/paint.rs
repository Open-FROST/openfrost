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
        if let Some(&r) = layout.input_rects.first() {
            paint_box(
                cx,
                r,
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
    paint_overflow(
        cx,
        layout.input_rects.last().copied(),
        layout.input_overflow,
        "inputs",
    );
}

fn paint_outputs(cx: &mut PaintCx, model: &TxModel, layout: &DiagramLayout) {
    let theme = *cx.theme();
    if model.outputs.is_empty() {
        if let Some(&r) = layout.output_rects.first() {
            paint_box(
                cx,
                r,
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
        let (fill, border) = if out.is_inferred_change {
            (theme.surface, theme.ink)
        } else {
            (theme.surface_alt, theme.line)
        };
        paint_box(cx, rect, &title, &amount, fill, border);
    }
    let last = layout.output_rects.last().copied();
    paint_overflow(cx, last, layout.output_overflow, "outputs");
}

fn paint_overflow(cx: &mut PaintCx, rect: Option<Rect>, count: usize, noun: &str) {
    if count == 0 {
        return;
    }
    if let Some(r) = rect {
        let theme = *cx.theme();
        let label = format!("+ {count} more {noun}");
        paint_box(
            cx,
            r,
            &label,
            "See linear details",
            theme.surface_alt,
            theme.line,
        );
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
    let y = rect.y + BOX_PAD_Y + paint_tx_heading(cx, rect, rect.y + BOX_PAD_Y, warn);
    paint_tx_body(cx, rect, y, fee, model);
}

fn paint_tx_body(cx: &mut PaintCx, rect: Rect, y: f32, fee: TxFee, model: &TxModel) {
    let theme = *cx.theme();
    let (x, inner_w) = (rect.x + BOX_PAD_X, (rect.w - BOX_PAD_X * 2.0).max(0.0));
    let fee_line = fee_display_line(fee, model.weight_wu);
    let h = draw_line(
        cx,
        Point::new(x, y),
        inner_w,
        &fee_line,
        TextStyle::Mono,
        theme.ink,
    );
    let meta = tx_meta_line(model);
    let _ = draw_line(
        cx,
        Point::new(x, y + h),
        inner_w,
        &meta,
        TextStyle::Small,
        theme.muted_text,
    );
}

fn paint_tx_heading(cx: &mut PaintCx, rect: Rect, y: f32, warn: bool) -> f32 {
    let theme = *cx.theme();
    let mut hx = rect.x + BOX_PAD_X;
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
    let head_w = (rect.right() - BOX_PAD_X - hx).max(0.0);
    draw_line(
        cx,
        Point::new(hx, y),
        head_w,
        "Transaction",
        TextStyle::Strong,
        theme.ink,
    )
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
