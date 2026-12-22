//! This module lays out, paints and builds accessibility nodes for [`super::sheet::DialogSheet`].

use crate::access_escape::paint_label;
use ofw_font::wrap;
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

const DEFAULT_TITLE: &str = "Dialog";
const MAX_TITLE_CHARS: usize = 160;
const MAX_DESC_CHARS: usize = 512;
const CARD_BASE_WIDTH: f32 = 460.0;
const CARD_MARGIN: f32 = 24.0;
const CARD_PAD: f32 = 16.0;
const FOCUS_GUTTER: f32 = 4.0;
const MIN_INNER_WIDTH: f32 = 32.0;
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
        self.geom.size = Size::new(non_neg(max.w), non_neg(max.h));
        if !self.open || self.geom.size.is_empty() {
            self.geom.card_rect = Rect::ZERO;
            self.geom.viewport_rect = Rect::ZERO;
            self.geom.scroll_content_h = 0.0;
            return self.geom.size;
        }
        let pad = CARD_PAD.min((self.geom.size.w * 0.25).floor()).max(0.0);
        let gutter = FOCUS_GUTTER.min((pad - 2.0).max(0.0));
        let margin =
            CARD_MARGIN.min((self.geom.size.w - pad * 2.0 - MIN_INNER_WIDTH).max(0.0) * 0.5);
        let max_w = (self.geom.size.w - margin * 2.0).max(0.0);
        let card_w = (CARD_BASE_WIDTH * cx.theme().text_scale).min(max_w);
        let inner_w = (card_w - pad * 2.0).max(0.0);
        self.geom.focus_gutter = gutter;
        let (title_h, desc_h) = self.layout_header_text(cx, inner_w);
        self.geom.content_size = self.content.layout(
            &mut cx.for_dialog_content(),
            Size::new(inner_w, MAX_CONTENT_H),
        );
        let max_card_h = (self.geom.size.h - CARD_MARGIN * 2.0).max(self.geom.size.h.min(120.0));
        self.place_card(title_h, desc_h, card_w, max_card_h, pad);
        self.geom.size
    }

    fn layout_header_text(&mut self, cx: &LayoutCx, inner_w: f32) -> (f32, f32) {
        let icon_w = if self.kind == DialogKind::Alert {
            ALERT_ICON + 6.0
        } else {
            0.0
        };
        let t_safe = sanitized_title(&self.title);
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
        let d_safe = paint_label(&self.description, MAX_DESC_CHARS);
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

    fn place_card(&mut self, title_h: f32, desc_h: f32, card_w: f32, max_card_h: f32, pad: f32) {
        let gutter = self.geom.focus_gutter;
        let clip_inset = (pad - gutter).max(0.0);
        let inner_w = (card_w - pad * 2.0).max(0.0);
        self.geom.heading_local = Rect::new(gutter, gutter, inner_w, title_h);
        let mut y = gutter + title_h;
        self.geom.desc_local = if desc_h > 0.0 {
            y += HEADER_GAP;
            let r = Rect::new(gutter, y, inner_w, desc_h);
            y += desc_h;
            r
        } else {
            Rect::ZERO
        };
        self.geom.content_y = y + HEADER_GAP;
        self.geom.scroll_content_h = self.geom.content_y + self.geom.content_size.h + gutter;
        let wanted_h = clip_inset * 2.0 + self.geom.scroll_content_h;
        let card_h = wanted_h.min(max_card_h);
        let cx = ((self.geom.size.w - card_w) * 0.5).max(0.0);
        let cy = ((self.geom.size.h - card_h) * 0.5).max(0.0);
        self.geom.card_rect = Rect::new(cx, cy, card_w, card_h);
        self.geom.viewport_rect = self.geom.card_rect.inset(clip_inset);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll());
    }

    pub(super) fn paint_sheet(&self, cx: &mut PaintCx) {
        if !self.open || self.geom.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        cx.fill_rect(
            Rect::from_origin_size(Point::ZERO, self.geom.size),
            SCRIM_COLOR,
        );
        cx.fill_rounded_rect(self.geom.card_rect, CORNER_RADIUS, theme.surface);
        cx.stroke_rect(self.geom.card_rect, 2.0, theme.ink);
        cx.push_clip(self.geom.viewport_rect);
        self.paint_header(cx);
        let content_rect = Rect::from_origin_size(self.content_origin(), self.geom.content_size);
        cx.paint_child(content_rect, self.content.as_ref());
        paint_scrollbar(
            cx,
            self.geom.viewport_rect,
            self.scroll_y,
            self.geom.scroll_content_h,
        );
        cx.pop_clip();
    }

    fn paint_header(&self, cx: &mut PaintCx) {
        let theme = *cx.theme();
        let origin = self.scroll_origin();
        let h_rect = self.geom.heading_local.translate(origin);
        let mut x = h_rect.x;
        if self.kind == DialogKind::Alert {
            let r = Rect::new(x, h_rect.y + 2.0, ALERT_ICON, ALERT_ICON);
            paint_warning_triangle(cx, r, theme.wait);
            x += ALERT_ICON + 6.0;
        }
        let t_lh = line_h(cx, TextStyle::Big);
        for (i, line) in self.title_lines.iter().enumerate() {
            let at = Point::new(x, h_rect.y + i as f32 * t_lh);
            cx.draw_text(line, at, TextStyle::Big, theme.ink);
        }
        self.paint_desc(cx, origin);
        if cx.is_focused(self.heading_id) {
            cx.record_focus_rect(h_rect, FocusRingStyle::Default);
        }
    }

    fn paint_desc(&self, cx: &mut PaintCx, origin: Point) {
        let d_rect = self.geom.desc_local.translate(origin);
        let d_lh = line_h(cx, TextStyle::Body);
        let color = cx.theme().muted_text;
        for (i, line) in self.desc_lines.iter().enumerate() {
            let at = Point::new(d_rect.x, d_rect.y + i as f32 * d_lh);
            cx.draw_text(line, at, TextStyle::Body, color);
        }
    }

    pub(super) fn build_sheet_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if !self.open {
            return None;
        }
        self.window_origin.set(builder.origin());
        let role = match self.kind {
            DialogKind::Standard => Role::Dialog,
            DialogKind::Alert => Role::AlertDialog,
        };
        let title = crate::access_escape::a11y_label(&self.title, DEFAULT_TITLE);
        let bounds = self.geom.card_rect.translate(builder.origin());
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

    fn emit_modal_inner(&self, b: &mut A11yBuilder, title: &crate::A11yText) -> Option<NodeId> {
        let mut desc_id = None;
        b.with_clip(self.geom.viewport_rect, |b| {
            let origin = self.scroll_origin();
            let h_bounds = self
                .geom
                .heading_local
                .translate(origin)
                .translate(b.origin());
            let h_live = b.add_leaf(A11yNode::new(
                self.heading_id,
                Role::Heading,
                title,
                h_bounds,
            ));
            desc_id = self.emit_desc_leaf(b, origin);
            b.with_origin(self.content_origin(), |b| {
                let _ = b.build_child(self.content.as_ref());
            });
            self.sync_heading_focusable(b, h_live);
        });
        desc_id
    }

    /// `sync_heading_focusable` makes the heading a focus stop when `focus_heading_first` asks for
    /// it. Otherwise the focus order decides after the build, through `offer_fallback_headings`.
    fn sync_heading_focusable(&self, b: &mut A11yBuilder, h_live: NodeId) {
        let hf = self.focus_heading_first;
        self.heading_focusable.set(hf);
        if hf {
            if let Some(node) = b.node_mut(h_live) {
                node.states.insert(States::FOCUSABLE);
                node.actions.focus = true;
            }
        }
    }

    fn emit_desc_leaf(&self, b: &mut A11yBuilder, origin: Point) -> Option<NodeId> {
        let desc = crate::access_escape::a11y_name("", &self.description, MAX_DESC_CHARS);
        if desc.trim().is_empty() {
            return None;
        }
        let did = b.id_for_key(A11yKey::model("ofw-ui:dialog-desc", self.id.raw()));
        let bounds = self.geom.desc_local.translate(origin).translate(b.origin());
        let mut dnode = A11yNode::new(did, Role::Text, String::new(), bounds);
        dnode.value = Some(A11yValue::Text(desc));
        Some(b.add_leaf(dnode))
    }
}

fn line_h(cx: &PaintCx, style: TextStyle) -> f32 {
    let pt = cx.theme().font_size(style);
    cx.fonts().for_style(style).line_metrics(pt).height()
}

fn sanitized_title(raw: &str) -> String {
    let safe = paint_label(raw, MAX_TITLE_CHARS);
    if safe.trim().is_empty() {
        DEFAULT_TITLE.to_string()
    } else {
        safe
    }
}
