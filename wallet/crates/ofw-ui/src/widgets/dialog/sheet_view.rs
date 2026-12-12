//! This module lays out, paints and builds accessibility nodes for [`super::sheet::DialogSheet`].

use ofw_font::{display_safe, wrap};
use ofw_raster::Color;

use super::scroll::paint_scrollbar;
use super::sheet::DialogSheet;
use super::DialogKind;
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, States};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle, CORNER_RADIUS};
use crate::widget::LayoutCx;
use crate::widgets::icons::paint_warning_triangle;

const MAX_TEXT_CHARS: usize = 320;
const CARD_BASE_WIDTH: f32 = 460.0;
const CARD_MARGIN: f32 = 24.0;
const CARD_PAD: f32 = 16.0;
const HEADER_GAP: f32 = 8.0;
const MAX_CONTENT_H: f32 = 16_384.0;
const ALERT_ICON: f32 = 16.0;
const SCRIM_COLOR: Color = Color {
    r: 0x10,
    g: 0x2F,
    b: 0x3B,
    a: 140,
};

impl DialogSheet {
    pub(super) fn layout_sheet(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        self.laid_out = true;
        self.size = Size::new(non_neg(max.w), non_neg(max.h));
        if !self.open || self.size.is_empty() {
            self.card_rect = Rect::ZERO;
            self.viewport_rect = Rect::ZERO;
            return self.size;
        }
        let avail_w = (self.size.w - CARD_MARGIN * 2.0).max(0.0);
        let max_w = if avail_w > 0.0 { avail_w } else { self.size.w };
        let card_w = (CARD_BASE_WIDTH * cx.theme().text_scale).min(max_w);
        let inner_w = (card_w - CARD_PAD * 2.0).max(0.0);
        let (title_h, desc_h) = self.layout_header_text(cx, inner_w);
        self.content_size = self.content.layout(cx, Size::new(inner_w, MAX_CONTENT_H));
        let max_card_h = (self.size.h - CARD_MARGIN * 2.0).max(self.size.h.min(120.0));
        self.place_card(title_h, desc_h, card_w, max_card_h);
        self.size
    }

    fn layout_header_text(&mut self, cx: &LayoutCx, inner_w: f32) -> (f32, f32) {
        let icon_w = if self.kind == DialogKind::Alert {
            ALERT_ICON + 6.0
        } else {
            0.0
        };
        let t_safe = display_safe(&self.title, MAX_TEXT_CHARS);
        let t_pt = cx.theme().font_size(TextStyle::Big);
        self.title_lines = wrap(
            cx.fonts().for_style(TextStyle::Big),
            &t_safe,
            t_pt,
            (inner_w - icon_w).max(1.0),
        );
        let title_h = (self.title_lines.len().max(1) as f32
            * non_neg(cx.line_height(TextStyle::Big)))
        .max(ALERT_ICON);
        let desc_h = self.layout_desc_text(cx, inner_w);
        (title_h, desc_h)
    }

    fn layout_desc_text(&mut self, cx: &LayoutCx, inner_w: f32) -> f32 {
        let d_safe = display_safe(&self.description, MAX_TEXT_CHARS);
        if d_safe.trim().is_empty() {
            self.desc_lines.clear();
            return 0.0;
        }
        let d_pt = cx.theme().font_size(TextStyle::Body);
        self.desc_lines = wrap(
            cx.fonts().for_style(TextStyle::Body),
            &d_safe,
            d_pt,
            inner_w.max(1.0),
        );
        self.desc_lines.len() as f32 * non_neg(cx.line_height(TextStyle::Body))
    }

    fn place_card(&mut self, title_h: f32, desc_h: f32, card_w: f32, max_card_h: f32) {
        let header_h = title_h
            + if desc_h > 0.0 {
                HEADER_GAP + desc_h
            } else {
                0.0
            };
        let wanted_h = CARD_PAD * 2.0 + header_h + HEADER_GAP + self.content_size.h;
        let card_h = wanted_h.min(max_card_h);
        let cx = ((self.size.w - card_w) * 0.5).max(0.0);
        let cy = ((self.size.h - card_h) * 0.5).max(0.0);
        self.card_rect = Rect::new(cx, cy, card_w, card_h);
        let inner_x = cx + CARD_PAD;
        let inner_w = (card_w - CARD_PAD * 2.0).max(0.0);
        let mut y = cy + CARD_PAD;
        self.heading_rect = Rect::new(inner_x, y, inner_w, title_h);
        y += title_h;
        self.desc_rect = if desc_h > 0.0 {
            y += HEADER_GAP;
            let r = Rect::new(inner_x, y, inner_w, desc_h);
            y += desc_h;
            r
        } else {
            Rect::ZERO
        };
        y += HEADER_GAP;
        let vp_h = (self.card_rect.bottom() - CARD_PAD - y).max(0.0);
        self.viewport_rect = Rect::new(inner_x, y, inner_w, vp_h);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll());
    }

    pub(super) fn paint_sheet(&self, cx: &mut PaintCx) {
        if !self.open || self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        cx.fill_rect(Rect::from_origin_size(Point::ZERO, self.size), SCRIM_COLOR);
        cx.fill_rounded_rect(self.card_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(self.card_rect, 2.0, theme.ink);
        cx.push_clip(self.card_rect);
        self.paint_header(cx);
        cx.push_clip(self.viewport_rect);
        let content_rect = Rect::from_origin_size(self.content_origin(), self.content_size);
        cx.paint_child(content_rect, self.content.as_ref());
        paint_scrollbar(cx, self.viewport_rect, self.scroll_y, self.content_size.h);
        cx.pop_clip();
        cx.pop_clip();
    }

    fn paint_header(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let mut x = self.heading_rect.x;
        if self.kind == DialogKind::Alert {
            let iy = self.heading_rect.y + 2.0;
            paint_warning_triangle(cx, Rect::new(x, iy, ALERT_ICON, ALERT_ICON), theme.wait);
            x += ALERT_ICON + 6.0;
        }
        let t_lh = cx
            .fonts()
            .for_style(TextStyle::Big)
            .line_metrics(theme.font_size(TextStyle::Big))
            .height();
        for (i, line) in self.title_lines.iter().enumerate() {
            let at = Point::new(x, self.heading_rect.y + i as f32 * t_lh);
            cx.draw_text(line, at, TextStyle::Big, theme.ink);
        }
        let d_lh = cx
            .fonts()
            .for_style(TextStyle::Body)
            .line_metrics(theme.font_size(TextStyle::Body))
            .height();
        for (i, line) in self.desc_lines.iter().enumerate() {
            let at = Point::new(self.desc_rect.x, self.desc_rect.y + i as f32 * d_lh);
            cx.draw_text(line, at, TextStyle::Body, theme.muted_text);
        }
        if cx.is_focused(self.heading_id) {
            cx.record_focus_rect(self.heading_rect, FocusRingStyle::Default);
        }
    }

    pub(super) fn build_sheet_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if !self.open {
            return None;
        }
        let role = match self.kind {
            DialogKind::Standard => Role::Dialog,
            DialogKind::Alert => Role::AlertDialog,
        };
        let title = display_safe(&self.title, MAX_TEXT_CHARS);
        let bounds = self.card_rect.translate(builder.origin());
        let mut modal = A11yNode::new(self.id, role, &title, bounds);
        modal.states.insert(States::MODAL);
        modal.actions.cancel = true;
        let mut desc_id = None;
        let live = builder.with_node(modal, |b| desc_id = self.emit_modal_inner(b, &title));
        if let Some(did) = desc_id {
            if let Some(node) = builder.node_mut(live) {
                node.relations.described_by = vec![did];
            }
        }
        Some(live)
    }

    fn emit_modal_inner(&self, b: &mut A11yBuilder, title: &str) -> Option<NodeId> {
        let mut hnode = A11yNode::new(
            self.heading_id,
            Role::Heading,
            title,
            self.heading_rect.translate(b.origin()),
        );
        if self.heading_is_focusable() {
            hnode.states.insert(States::FOCUSABLE);
            hnode.actions.focus = true;
        }
        b.add_leaf(hnode);
        let desc = display_safe(&self.description, MAX_TEXT_CHARS);
        let desc_id = if !desc.trim().is_empty() {
            let did = b.id_for_key(A11yKey::model("ofw-ui:dialog-desc", self.id.raw()));
            let bounds = self.desc_rect.translate(b.origin());
            let mut dnode = A11yNode::new(did, Role::Text, String::new(), bounds);
            dnode.value = Some(A11yValue::Text(desc));
            Some(b.add_leaf(dnode))
        } else {
            None
        };
        b.with_clip(self.viewport_rect, |b| {
            b.with_origin(self.content_origin(), |b| {
                let _ = b.build_child(self.content.as_ref());
            });
        });
        desc_id
    }
}
