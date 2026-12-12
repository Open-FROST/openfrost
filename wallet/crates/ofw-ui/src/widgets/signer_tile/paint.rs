//! This module lays out and paints [`SignerTile`] cards, transport shapes, assurance badges and
//! status lines.

use ofw_font::ellipsize;
use ofw_raster::Color;

use super::info::{
    meta_summary, state_value_text, tile_group_name, Assurance, SignerTileState, SignerTransport,
};
use super::SignerTile;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, CORNER_RADIUS, DEFAULT_TARGET_SIZE};
use crate::widget::{LayoutCx, Widget};
use crate::widgets::icons::{
    paint_check, paint_clock, paint_filled_dot, paint_hollow_circle, paint_nostr_symbol,
    paint_qr_symbol, paint_usb_symbol, paint_warning_triangle,
};

const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 7.0;
const COL_GAP: f32 = 10.0;
const LINE_GAP: f32 = 2.0;
const ICON_SIZE: f32 = 13.0;
const ICON_GAP: f32 = 6.0;
const SELECT_BAR_W: f32 = 4.0;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;

impl SignerTile {
    pub(super) fn layout_tile(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let check_sz = self
            .checkbox
            .layout(cx, Size::new(DEFAULT_TARGET_SIZE, DEFAULT_TARGET_SIZE));
        let act_sz = self.action_btn.as_mut().map_or(Size::ZERO, |btn| {
            btn.layout(cx, Size::new((max.w - PAD_X * 2.0).max(0.0), max.h))
        });
        let title_h = non_neg(cx.line_height(TextStyle::Strong));
        let meta_h = non_neg(cx.line_height(TextStyle::Small)).max(ICON_SIZE);
        let status_h = non_neg(cx.line_height(TextStyle::Body)).max(ICON_SIZE);
        let text_x = PAD_X + SELECT_BAR_W + check_sz.w + COL_GAP;
        let inline_act = act_sz.w > 0.0 && max.w >= text_x + act_sz.w + 140.0;
        let reserve = if inline_act { act_sz.w + COL_GAP } else { 0.0 };
        let text_w = (max.w - text_x - PAD_X - reserve).max(0.0);
        let y_meta = PAD_Y + title_h + LINE_GAP;
        let y_status = y_meta + meta_h + LINE_GAP;
        self.meta_rect = Rect::new(text_x, y_meta, text_w, meta_h);
        self.status_rect = Rect::new(text_x, y_status, text_w, status_h);
        let base_h = (y_status + status_h + PAD_Y).max(check_sz.h + PAD_Y * 2.0);
        let total_h = self.place_action(max.w, text_x, base_h, inline_act, act_sz);
        let check_y = ((total_h - check_sz.h) * 0.5).max(PAD_Y);
        self.check_rect = Rect::new(PAD_X + SELECT_BAR_W, check_y, check_sz.w, check_sz.h);
        self.size = Size::new(max.w, total_h.min(max.h));
        self.size
    }

    fn place_action(
        &mut self,
        max_w: f32,
        text_x: f32,
        base_h: f32,
        inline: bool,
        act_sz: Size,
    ) -> f32 {
        if act_sz.w <= 0.0 {
            self.action_rect = Rect::ZERO;
            return base_h;
        }
        if inline {
            let ax = (max_w - PAD_X - act_sz.w).max(text_x);
            let ay = ((base_h - act_sz.h) * 0.5).max(PAD_Y);
            self.action_rect = Rect::new(ax, ay, act_sz.w, act_sz.h);
            return base_h;
        }
        let ay = self.status_rect.bottom() + LINE_GAP * 2.0;
        let aw = act_sz.w.min((max_w - text_x - PAD_X).max(0.0));
        self.action_rect = Rect::new(text_x, ay, aw, act_sz.h);
        ay + act_sz.h + PAD_Y
    }

    pub(super) fn paint_tile(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        self.paint_card_frame(cx, bounds);
        cx.push_clip(bounds);
        cx.paint_child(self.check_rect, &self.checkbox);
        self.paint_title_and_meta(cx);
        self.paint_status_line(cx);
        if let Some(btn) = &self.action_btn {
            cx.paint_child(self.action_rect, btn);
        }
        cx.pop_clip();
    }

    fn paint_card_frame(&self, cx: &mut PaintCx, bounds: Rect) {
        let theme = *cx.theme();
        cx.fill_rounded_rect(bounds, CORNER_RADIUS, theme.surface);
        if self.disabled {
            cx.stroke_dashed_rect(bounds, 1.0, DASH_LEN, DASH_GAP, theme.ink);
        } else if self.is_selected() {
            cx.stroke_rect(bounds, 2.0, theme.ink);
            let stripe = Rect::new(2.0, 2.0, SELECT_BAR_W, (bounds.h - 4.0).max(0.0));
            cx.fill_rect(stripe, theme.accent);
        } else {
            cx.stroke_rect(bounds, 1.0, theme.line);
        }
    }

    fn paint_title_and_meta(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let title_rect = Rect::new(
            self.meta_rect.x,
            PAD_Y,
            self.meta_rect.w,
            (self.meta_rect.y - PAD_Y).max(0.0),
        );
        paint_clipped(
            cx,
            title_rect,
            &tile_group_name(&self.info),
            TextStyle::Strong,
            theme.ink,
        );
        let mut mx = self.meta_rect.x;
        let iy = self.meta_rect.y + (self.meta_rect.h - ICON_SIZE).max(0.0) * 0.5;
        if self.info.assurance == Assurance::Standard {
            paint_warning_triangle(cx, Rect::new(mx, iy, ICON_SIZE, ICON_SIZE), theme.wait);
            mx += ICON_SIZE + ICON_GAP;
        }
        let color = if self.info.assurance == Assurance::Standard {
            theme.ink
        } else {
            theme.muted_text
        };
        let w = (self.meta_rect.right() - mx).max(0.0);
        let rest = Rect::new(mx, self.meta_rect.y, w, self.meta_rect.h);
        paint_clipped(cx, rest, &meta_summary(&self.info), TextStyle::Small, color);
    }

    fn paint_status_line(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let sx = self.paint_status_icons(cx);
        let text = format!(
            "{} · {}",
            self.info.transport.label(),
            state_value_text(&self.info.state)
        );
        let color = if matches!(self.info.state, SignerTileState::Offline) {
            theme.muted_text
        } else {
            theme.ink
        };
        let w = (self.status_rect.right() - sx).max(0.0);
        let rest = Rect::new(sx, self.status_rect.y, w, self.status_rect.h);
        paint_clipped(cx, rest, &text, TextStyle::Body, color);
    }

    fn paint_status_icons(&self, cx: &mut PaintCx) -> f32 {
        let theme = *cx.theme();
        let mut sx = self.status_rect.x;
        let iy = self.status_rect.y + (self.status_rect.h - ICON_SIZE).max(0.0) * 0.5;
        let t_color = match (self.info.transport, &self.info.state) {
            (SignerTransport::Nostr, SignerTileState::AskedOverNostr { .. }) => theme.wait,
            _ => theme.ink,
        };
        let r = Rect::new(sx, iy, ICON_SIZE, ICON_SIZE);
        paint_transport_icon(cx, self.info.transport, r, t_color);
        sx += ICON_SIZE + ICON_GAP;
        if !state_repeats_transport(self.info.transport, &self.info.state) {
            let sr = Rect::new(sx, iy, ICON_SIZE, ICON_SIZE);
            paint_state_icon(cx, &self.info.state, sr);
            sx += ICON_SIZE + ICON_GAP;
        }
        sx
    }
}

fn state_repeats_transport(transport: SignerTransport, state: &SignerTileState) -> bool {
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

fn paint_transport_icon(cx: &mut PaintCx, transport: SignerTransport, rect: Rect, color: Color) {
    match transport {
        SignerTransport::Usb => paint_usb_symbol(cx, rect, color),
        SignerTransport::Qr => paint_qr_symbol(cx, rect, color),
        SignerTransport::Nostr => paint_nostr_symbol(cx, rect, color),
    }
}

fn paint_state_icon(cx: &mut PaintCx, state: &SignerTileState, rect: Rect) {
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

const BOX_SIZE: f32 = 20.0;
const BOX_BORDER_W: f32 = 2.0;

pub(super) fn paint_checkbox_box(cx: &mut PaintCx, size: Size, checked: bool, disabled: bool) {
    if size.is_empty() {
        return;
    }
    let theme = *cx.theme();
    let side = BOX_SIZE.min(size.w).min(size.h);
    let box_rect = Rect::new((size.w - side) * 0.5, (size.h - side) * 0.5, side, side);
    if disabled {
        cx.fill_rounded_rect(box_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_dashed_rect(box_rect, 1.0, DASH_LEN, DASH_GAP, theme.ink);
    } else {
        let fill = if checked { theme.accent } else { theme.surface };
        cx.fill_rounded_rect(box_rect, CORNER_RADIUS, theme.ink);
        let inner = box_rect.inset(BOX_BORDER_W);
        if !inner.is_empty() {
            cx.fill_rounded_rect(inner, (CORNER_RADIUS - BOX_BORDER_W).max(0.0), fill);
        }
    }
    if checked {
        paint_check(cx, box_rect.inset(3.0), theme.ink);
    }
}

fn paint_clipped(cx: &mut PaintCx, rect: Rect, text: &str, style: TextStyle, color: Color) {
    if rect.is_empty() {
        return;
    }
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, text, pt, rect.w);
    if shown.is_empty() {
        return;
    }
    let lh = font.line_metrics(pt).height();
    let ty = rect.y + (rect.h - lh).max(0.0) * 0.5;
    cx.draw_text(&shown, Point::new(rect.x, ty), style, color);
}
