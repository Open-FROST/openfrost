//! This module lays out and paints [`SignerTile`] cards, dedicated assurance lines and wrapped
//! status or recovery text.

use ofw_font::wrap;

use super::info::{
    device_summary, tile_group_name, visible_status_text, Assurance, SignerTileState,
    SignerTransport,
};
use super::paint_icons::{
    paint_card_frame, paint_clipped, paint_lines, paint_state_icon, paint_transport_icon,
    state_repeats_transport, style_line_h,
};
use super::{SignerTile, TileGeom};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE};
use crate::widget::{LayoutCx, Widget};
use crate::widgets::icons::paint_warning_triangle;
use crate::widgets::whole::encloses;

const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 7.0;
const COL_GAP: f32 = 10.0;
const LINE_GAP: f32 = 2.0;
const ICON_SIZE: f32 = 13.0;
const ICON_GAP: f32 = 6.0;
const SELECT_BAR_W: f32 = 4.0;

impl SignerTile {
    pub(super) fn layout_tile(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        if max.w <= 0.0 || max.h <= 0.0 {
            return self.reset_empty(cx);
        }
        let check_sz = self
            .checkbox
            .layout(cx, Size::new(DEFAULT_TARGET_SIZE, DEFAULT_TARGET_SIZE));
        let text_x = PAD_X + SELECT_BAR_W + check_sz.w + COL_GAP;
        let full_text_w = (max.w - text_x - PAD_X).max(0.0);
        let act_sz = self.action_btn.as_mut().map_or(Size::ZERO, |btn| {
            btn.layout(cx, Size::new(full_text_w, max.h))
        });
        let inline_act = act_sz.w > 0.0 && max.w >= text_x + act_sz.w + 140.0;
        let text_w = if inline_act {
            (full_text_w - act_sz.w - COL_GAP).max(0.0)
        } else {
            full_text_w
        };
        let title_h = non_neg(cx.line_height(TextStyle::Strong));
        self.geom.title_rect = Rect::new(text_x, PAD_Y, text_w, title_h);
        let y_meta = self.layout_meta_and_assurance(cx, text_x, PAD_Y + title_h + LINE_GAP, text_w);
        let y_status = self.layout_status_block(cx, text_x, y_meta + LINE_GAP, text_w);
        let base_h = (y_status + PAD_Y).max(check_sz.h + PAD_Y * 2.0);
        let total_h = self.place_action(max.w, text_x, base_h, inline_act, act_sz);
        let check_y = ((total_h - check_sz.h) * 0.5).max(PAD_Y);
        self.geom.check_rect = Rect::new(PAD_X + SELECT_BAR_W, check_y, check_sz.w, check_sz.h);
        self.geom.size = Size::new(max.w, total_h.min(max.h));
        self.clamp_hidden_children(cx);
        self.geom.size
    }

    fn reset_empty(&mut self, cx: &mut LayoutCx) -> Size {
        let _ = self.checkbox.layout(cx, Size::ZERO);
        if let Some(btn) = &mut self.action_btn {
            let _ = btn.layout(cx, Size::ZERO);
        }
        self.geom = TileGeom::default();
        Size::ZERO
    }

    /// `clamp_hidden_children` empties each control that the tile does not show whole, because a
    /// control cut by the tile's edge would take presses and focus while partly out of sight.
    fn clamp_hidden_children(&mut self, cx: &mut LayoutCx) {
        let bounds = Rect::from_origin_size(Point::ZERO, self.geom.size);
        if !encloses(bounds, self.geom.check_rect) {
            let _ = self.checkbox.layout(cx, Size::ZERO);
            self.geom.check_rect = Rect::ZERO;
        }
        if !encloses(bounds, self.geom.action_rect) {
            if let Some(btn) = &mut self.action_btn {
                let _ = btn.layout(cx, Size::ZERO);
            }
            self.geom.action_rect = Rect::ZERO;
        }
    }

    fn layout_meta_and_assurance(&mut self, cx: &LayoutCx, x: f32, y: f32, text_w: f32) -> f32 {
        let line_h = non_neg(cx.line_height(TextStyle::Small)).max(ICON_SIZE);
        let dev = device_summary(&self.info);
        let warn_w = if self.info.assurance == Assurance::Standard {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        };
        let label = self.info.assurance.label();
        let assur_w = warn_w + non_neg(cx.measure_line(label, TextStyle::Small).w);
        let dev_w = non_neg(cx.measure_line(&dev, TextStyle::Small).w);
        if !dev.is_empty() && dev_w + 10.0 + assur_w <= text_w {
            self.assurance_lines = vec![label.to_string()];
            self.geom.meta_rect = Rect::new(x, y, dev_w, line_h);
            self.geom.assurance_rect = Rect::new(x + dev_w + 10.0, y, assur_w, line_h);
            return y + line_h;
        }
        self.layout_wrapped_meta(cx, x, y, text_w, &dev, warn_w)
    }

    fn layout_wrapped_meta(
        &mut self,
        cx: &LayoutCx,
        x: f32,
        y: f32,
        text_w: f32,
        dev: &str,
        warn_w: f32,
    ) -> f32 {
        let small_h = non_neg(cx.line_height(TextStyle::Small));
        let line_h = small_h.max(ICON_SIZE);
        let mut cy = y;
        self.geom.meta_rect = if dev.is_empty() {
            Rect::ZERO
        } else {
            let r = Rect::new(x, cy, text_w, line_h);
            cy += line_h + LINE_GAP;
            r
        };
        let font = cx.fonts().for_style(TextStyle::Small);
        let pt = cx.theme().font_size(TextStyle::Small);
        let label = self.info.assurance.label();
        self.assurance_lines = wrap(font, label, pt, (text_w - warn_w).max(1.0));
        let ah = (self.assurance_lines.len().max(1) as f32 * small_h).max(ICON_SIZE);
        self.geom.assurance_rect = Rect::new(x, cy, text_w, ah);
        cy + ah
    }

    fn layout_status_block(&mut self, cx: &LayoutCx, x: f32, y: f32, text_w: f32) -> f32 {
        let icon_count = if state_repeats_transport(self.info.transport, &self.info.state) {
            1.0
        } else {
            2.0
        };
        let icons_w = icon_count * (ICON_SIZE + ICON_GAP);
        let font = cx.fonts().for_style(TextStyle::Body);
        let pt = cx.theme().font_size(TextStyle::Body);
        let text = visible_status_text(&self.info);
        self.status_lines = wrap(font, &text, pt, (text_w - icons_w).max(1.0));
        let lh = non_neg(cx.line_height(TextStyle::Body));
        let sh = (self.status_lines.len().max(1) as f32 * lh).max(ICON_SIZE);
        self.geom.status_rect = Rect::new(x, y, text_w, sh);
        y + sh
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
            self.geom.action_rect = Rect::ZERO;
            return base_h;
        }
        if inline {
            let ax = (max_w - PAD_X - act_sz.w).max(text_x);
            let ay = ((base_h - act_sz.h) * 0.5).max(PAD_Y);
            self.geom.action_rect = Rect::new(ax, ay, act_sz.w, act_sz.h);
            return base_h;
        }
        let ay = self.geom.status_rect.bottom() + LINE_GAP * 2.0;
        self.geom.action_rect = Rect::new(text_x, ay, act_sz.w, act_sz.h);
        ay + act_sz.h + PAD_Y
    }

    pub(super) fn paint_tile(&self, cx: &mut PaintCx) {
        if self.geom.size.is_empty() {
            return;
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.geom.size);
        paint_card_frame(cx, bounds, self.disabled, self.is_selected());
        cx.push_clip(bounds);
        if !self.geom.check_rect.is_empty() {
            cx.paint_child(self.geom.check_rect, &self.checkbox);
        }
        self.paint_title_and_meta(cx);
        self.paint_status_line(cx);
        if self.action_visible() {
            if let Some(btn) = &self.action_btn {
                cx.paint_child(self.geom.action_rect, btn);
            }
        }
        cx.pop_clip();
    }

    fn paint_title_and_meta(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        paint_clipped(
            cx,
            self.geom.title_rect,
            &tile_group_name(&self.info),
            TextStyle::Strong,
            theme.ink,
        );
        if !self.geom.meta_rect.is_empty() {
            paint_clipped(
                cx,
                self.geom.meta_rect,
                &device_summary(&self.info),
                TextStyle::Small,
                theme.muted_text,
            );
        }
        self.paint_assurance(cx);
    }

    fn paint_assurance(&self, cx: &mut PaintCx) {
        let rect = self.geom.assurance_rect;
        if rect.is_empty() {
            return;
        }
        let (theme, lh) = (*cx.theme(), style_line_h(cx, TextStyle::Small));
        let mut ax = rect.x;
        let color = if self.info.assurance == Assurance::Standard {
            let iy = rect.y + (lh.max(ICON_SIZE) - ICON_SIZE) * 0.5;
            paint_warning_triangle(cx, Rect::new(ax, iy, ICON_SIZE, ICON_SIZE), theme.wait);
            ax += ICON_SIZE + ICON_GAP;
            theme.ink
        } else {
            theme.muted_text
        };
        paint_lines(
            cx,
            ax,
            rect.y,
            lh,
            &self.assurance_lines,
            TextStyle::Small,
            color,
        );
    }

    fn paint_status_line(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let sx = self.paint_status_icons(cx);
        let color = if matches!(self.info.state, SignerTileState::Offline) {
            theme.muted_text
        } else {
            theme.ink
        };
        let lh = style_line_h(cx, TextStyle::Body);
        paint_lines(
            cx,
            sx,
            self.geom.status_rect.y,
            lh,
            &self.status_lines,
            TextStyle::Body,
            color,
        );
    }

    fn paint_status_icons(&self, cx: &mut PaintCx) -> f32 {
        let (theme, lh) = (*cx.theme(), style_line_h(cx, TextStyle::Body));
        let mut sx = self.geom.status_rect.x;
        let iy = self.geom.status_rect.y + (lh.max(ICON_SIZE) - ICON_SIZE) * 0.5;
        let t_color = match (self.info.transport, &self.info.state) {
            (SignerTransport::Nostr, SignerTileState::AskedOverNostr { .. }) => theme.wait,
            _ => theme.ink,
        };
        paint_transport_icon(
            cx,
            self.info.transport,
            Rect::new(sx, iy, ICON_SIZE, ICON_SIZE),
            t_color,
        );
        sx += ICON_SIZE + ICON_GAP;
        if !state_repeats_transport(self.info.transport, &self.info.state) {
            paint_state_icon(
                cx,
                &self.info.state,
                Rect::new(sx, iy, ICON_SIZE, ICON_SIZE),
            );
            sx += ICON_SIZE + ICON_GAP;
        }
        sx
    }
}
