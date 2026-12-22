//! This module paints transport icons, state shapes, checkboxes and clipped text lines for
//! [`super::SignerTile`].

use ofw_raster::Color;

use super::info::{SignerTileState, SignerTransport};
use crate::fonts::ellipsize;
use crate::geometry::{Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS};
use crate::widgets::icons::{
    paint_check, paint_clock, paint_filled_dot, paint_hollow_circle, paint_nostr_symbol,
    paint_qr_symbol, paint_usb_symbol, paint_warning_triangle,
};

pub(super) const DASH_LEN: f32 = 4.0;
pub(super) const DASH_GAP: f32 = 3.0;

pub(super) fn state_repeats_transport(transport: SignerTransport, state: &SignerTileState) -> bool {
    matches!(
        (transport, state),
        (SignerTransport::Usb, SignerTileState::PlugIn)
            | (SignerTransport::Qr, SignerTileState::ShowQr)
            | (
                SignerTransport::Nostr,
                SignerTileState::AskedOverNostr { .. }
            )
    )
}

pub(super) fn paint_transport_icon(
    cx: &mut PaintCx,
    transport: SignerTransport,
    rect: Rect,
    color: Color,
) {
    match transport {
        SignerTransport::File => crate::widgets::icons::paint_file_symbol(cx, rect, color),
        SignerTransport::Usb => paint_usb_symbol(cx, rect, color),
        SignerTransport::Qr => paint_qr_symbol(cx, rect, color),
        SignerTransport::Nostr => paint_nostr_symbol(cx, rect, color),
    }
}

pub(super) fn paint_state_icon(cx: &mut PaintCx, state: &SignerTileState, rect: Rect) {
    let theme = *cx.theme();
    match state {
        SignerTileState::Ready => paint_filled_dot(cx, rect, theme.ok),
        SignerTileState::PlugIn => paint_usb_symbol(cx, rect, theme.ink),
        SignerTileState::ShowQr => paint_qr_symbol(cx, rect, theme.ink),
        SignerTileState::AskedOverNostr { .. } => paint_nostr_symbol(cx, rect, theme.wait),
        SignerTileState::Waiting => paint_clock(cx, rect, theme.wait),
        SignerTileState::Signed => paint_check(cx, rect, theme.ok),
        SignerTileState::Offline => paint_hollow_circle(cx, rect, theme.ink),
        SignerTileState::Error { .. } => paint_warning_triangle(cx, rect, theme.wait),
    }
}

pub(super) fn paint_checkbox_box(cx: &mut PaintCx, size: Size, checked: bool, disabled: bool) {
    if size.is_empty() {
        return;
    }
    let theme = *cx.theme();
    let side = 20.0_f32.min(size.w).min(size.h);
    let box_rect = Rect::new((size.w - side) * 0.5, (size.h - side) * 0.5, side, side);
    if disabled {
        cx.fill_rounded_rect(box_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_dashed_rect(box_rect, 1.0, DASH_LEN, DASH_GAP, theme.ink);
    } else {
        let fill = if checked { theme.accent } else { theme.surface };
        cx.fill_rounded_rect(box_rect, CORNER_RADIUS, theme.ink);
        let inner = box_rect.inset(2.0);
        if !inner.is_empty() {
            cx.fill_rounded_rect(inner, (CORNER_RADIUS - 2.0).max(0.0), fill);
        }
    }
    if checked {
        paint_check(cx, box_rect.inset(3.0), theme.ink);
    }
}

pub(super) fn paint_card_frame(cx: &mut PaintCx, bounds: Rect, disabled: bool, selected: bool) {
    let theme = *cx.theme();
    cx.fill_rounded_rect(bounds, CORNER_RADIUS, theme.surface);
    if disabled {
        cx.stroke_dashed_rect(bounds, 1.0, DASH_LEN, DASH_GAP, theme.ink);
    } else if selected {
        cx.stroke_rect(bounds, 2.0, theme.ink);
        let stripe = Rect::new(2.0, 2.0, 4.0, (bounds.h - 4.0).max(0.0));
        cx.fill_rect(stripe, theme.accent);
    } else {
        cx.stroke_rect(bounds, 1.0, theme.line);
    }
}

pub(super) fn style_line_h(cx: &PaintCx, style: TextStyle) -> f32 {
    let pt = cx.theme().font_size(style);
    cx.fonts().for_style(style).line_metrics(pt).height()
}

pub(super) fn paint_lines(
    cx: &mut PaintCx,
    x: f32,
    y: f32,
    lh: f32,
    lines: &[String],
    style: TextStyle,
    color: Color,
) {
    for (idx, line) in lines.iter().enumerate() {
        cx.draw_text(line, Point::new(x, y + idx as f32 * lh), style, color);
    }
}

pub(super) fn paint_clipped(
    cx: &mut PaintCx,
    rect: Rect,
    text: &str,
    style: TextStyle,
    color: Color,
) {
    if rect.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, text, pt, rect.w);
    if !shown.is_empty() {
        let lh = font.line_metrics(pt).height();
        let ty = rect.y + (rect.h - lh).max(0.0) * 0.5;
        cx.draw_text(&shown, Point::new(rect.x, ty), style, color);
    }
}
