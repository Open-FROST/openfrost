//! This module paints [`SideRail`] chrome, computes item rectangles and emits item accessibility
//! nodes.

use ofw_raster::Color;

use super::{SideRail, FALLBACK_ITEM_LABEL, ITEM_GAP, RAIL_PAD_X, RAIL_PAD_Y};
use crate::access::{A11yBuilder, A11yNode, NodeId, Role, SetInfo, States};
use crate::access_escape::paint_label;
use crate::fonts::ellipsize;
use crate::geometry::{Point, Rect};
use crate::render::PaintCx;
use crate::theme::{
    FocusRingStyle, TextStyle, CORNER_RADIUS, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH,
};

const MAX_LABEL_CHARS: usize = 160;
const ITEM_TEXT_PAD_X: f32 = 12.0;
const CURRENT_INSET: f32 = 2.0;
const DASH_LEN: f32 = 4.0;
const DASH_GAP: f32 = 3.0;

impl SideRail {
    pub(super) fn item_rect(&self, index: usize) -> Rect {
        let w = (self.size.w - RAIL_PAD_X * 2.0).max(0.0);
        let y = RAIL_PAD_Y + index as f32 * (self.item_height + ITEM_GAP) - self.scroll_y;
        Rect::new(RAIL_PAD_X, y, w, self.item_height)
    }

    pub(super) fn max_scroll(&self) -> f32 {
        let count = self.items.len() as f32;
        let gaps = self.items.len().saturating_sub(1) as f32 * ITEM_GAP;
        let total = RAIL_PAD_Y * 2.0 + count * self.item_height + gaps;
        (total - self.size.h).max(0.0)
    }

    pub(super) fn active_visible(&self) -> bool {
        let row = self.item_rect(self.active);
        row.y >= 0.0 && row.bottom() <= self.size.h
    }

    pub(super) fn finish_layout(&mut self, size: crate::Size, keep_visible: bool) {
        self.size = size;
        self.scroll_y = self.scroll_y.min(self.max_scroll());
        if keep_visible && !self.active_visible() {
            self.ensure_active_visible();
        }
    }

    pub(crate) fn reveal_entry(&mut self) -> bool {
        let before = self.scroll_y;
        if !self.active_visible() {
            self.ensure_active_visible();
        }
        before != self.scroll_y
    }

    pub(super) fn ensure_active_visible(&mut self) {
        if self.items.is_empty() || self.size.h <= 0.0 {
            self.scroll_y = 0.0;
            return;
        }
        let pad = RAIL_PAD_Y.min(((self.size.h - self.item_height) * 0.5).max(0.0));
        let top = RAIL_PAD_Y + self.active as f32 * (self.item_height + ITEM_GAP);
        let bottom = top + self.item_height;
        if self.item_height >= self.size.h || top < self.scroll_y + pad {
            self.scroll_y = (top - pad).max(0.0);
        } else if bottom > self.scroll_y + self.size.h - pad {
            self.scroll_y = (bottom - self.size.h + pad).max(0.0);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll());
    }

    pub(super) fn build_items_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut active_live = None;
        let clip = Rect::from_origin_size(Point::ZERO, self.size);
        b.with_clip(clip, |b| {
            for (idx, item) in self.items.iter().enumerate() {
                let live = self.emit_item_a11y(b, idx, item);
                if idx == self.active && item.enabled {
                    active_live = Some(live);
                }
            }
        });
        active_live
    }

    fn item_name(&self, idx: usize, item: &super::RailItem) -> crate::A11yText {
        let Some(reason) = self.badges.get(&idx) else {
            return crate::access_escape::a11y_label(&item.label, FALLBACK_ITEM_LABEL);
        };
        let budget = super::BADGED_LIMIT - reason.chars().count();
        // A clipped reason already carries the notice for the whole name.
        let name = if reason.ends_with(crate::access_escape::TRUNCATED) {
            crate::access_escape::a11y_cell(&item.label, usize::MAX, budget)
        } else {
            crate::access_escape::a11y_name("", &item.label, budget)
        };
        let label = if name.trim().is_empty() {
            FALLBACK_ITEM_LABEL.into()
        } else {
            name
        };
        crate::A11yText::join([label, reason.clone()], super::SEPARATOR)
    }

    fn emit_item_a11y(&self, b: &mut A11yBuilder, idx: usize, item: &super::RailItem) -> NodeId {
        let label = self.item_name(idx, item);
        let bounds = self.item_rect(idx).translate(b.origin());
        let mut node = A11yNode::new(item.id, Role::Button, label, bounds);
        node.set_info = Some(SetInfo {
            position: idx + 1,
            size: self.items.len(),
        });
        if idx == self.current && item.enabled {
            node.states.insert(States::CURRENT | States::SELECTED);
        }
        if item.enabled {
            node.actions.press = true;
            node.actions.focus = true;
        } else {
            node.states.insert(States::DISABLED);
        }
        let live_id = b.add_leaf(node);
        let mut map = self.a11y_items.borrow_mut();
        map.insert(item.id, idx);
        map.insert(live_id, idx);
        live_id
    }

    pub(super) fn paint_rail(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        cx.fill_rect(bounds, theme.rail);
        cx.push_clip(bounds);
        for (idx, item) in self.items.iter().enumerate() {
            let rect = self.item_rect(idx);
            if rect.bottom() <= 0.0 || rect.y >= self.size.h {
                continue;
            }
            let label = sanitize_text(&item.label, FALLBACK_ITEM_LABEL);
            self.paint_item(cx, rect, &label, idx, item.enabled);
        }
        cx.pop_clip();
        self.record_active_focus(cx, bounds);
    }

    fn paint_item(&self, cx: &mut PaintCx, rect: Rect, label: &str, index: usize, enabled: bool) {
        let theme = *cx.theme();
        let (style, text_color, badge_ink) = if index == self.current && enabled {
            paint_current_pill(cx, rect, theme.accent, theme.ink);
            (TextStyle::Strong, theme.ink, theme.accent)
        } else if !enabled {
            cx.stroke_dashed_rect(rect, 1.0, DASH_LEN, DASH_GAP, theme.rail_text);
            (TextStyle::Body, theme.rail_text, theme.rail)
        } else {
            (TextStyle::Body, theme.rail_text, theme.rail)
        };
        let mut text_rect = rect;
        if self.badges.contains_key(&index) {
            text_rect.w -= paint_badge(cx, rect, text_color, badge_ink);
        }
        paint_item_label(cx, text_rect, label, style, text_color);
    }

    fn record_active_focus(&self, cx: &mut PaintCx, bounds: Rect) {
        if !cx.is_focused(self.id) || !self.has_enabled() {
            return;
        }
        if self.items.get(self.active).is_none_or(|i| !i.enabled) {
            return;
        }
        let safe = bounds.inset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH);
        if safe.is_empty() {
            return;
        }
        let rect = self.item_rect(self.active);
        let focus_rect = rect
            .intersect(safe)
            .unwrap_or_else(|| edge_focus_rect(rect, safe));
        cx.record_focus_rect(focus_rect, FocusRingStyle::OnRail);
    }
}

fn sanitize_text(raw: &str, fallback: &str) -> String {
    let safe = paint_label(raw, MAX_LABEL_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

fn paint_badge(cx: &mut PaintCx, rect: Rect, color: Color, ink: Color) -> f32 {
    const LABEL_GAP: f32 = 4.0;
    const BADGE_SIZE: f32 = 18.0;
    let side = BADGE_SIZE * cx.theme().text_scale;
    if rect.w < side + ITEM_TEXT_PAD_X * 2.0 {
        return 0.0;
    }
    let x = rect.right() - ITEM_TEXT_PAD_X - side;
    let y = rect.y + (rect.h - side) / 2.0;
    cx.fill_rounded_rect(Rect::new(x, y, side, side), CORNER_RADIUS, color);
    let style = TextStyle::Strong;
    let font = cx.fonts().for_style(style);
    let pt = cx.theme().font_size(style);
    let dx = (side - ofw_font::layout_line(font, "!", pt).width) / 2.0;
    let dy = (side - font.line_metrics(pt).height()) / 2.0;
    cx.draw_text("!", Point::new(x + dx, y + dy), style, ink);
    side + LABEL_GAP
}

fn edge_focus_rect(rect: Rect, safe: Rect) -> Rect {
    let y = if rect.bottom() <= safe.y {
        safe.y
    } else {
        (safe.bottom() - 4.0).max(safe.y)
    };
    Rect::new(
        rect.x.max(safe.x),
        y,
        rect.w.min(safe.w),
        4.0_f32.min(safe.h),
    )
}

fn paint_current_pill(cx: &mut PaintCx, rect: Rect, fill: Color, border: Color) {
    cx.fill_rounded_rect(rect, CORNER_RADIUS, fill);
    let inset = rect.inset(CURRENT_INSET);
    if !inset.is_empty() {
        cx.stroke_rect(inset, CURRENT_INSET, border);
    }
}

fn paint_item_label(cx: &mut PaintCx, rect: Rect, label: &str, style: TextStyle, color: Color) {
    let max_w = (rect.w - ITEM_TEXT_PAD_X * 2.0).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    let pt = cx.theme().font_size(style);
    let font = cx.fonts().for_style(style);
    let shown = ellipsize(font, label, pt, max_w);
    if shown.is_empty() {
        return;
    }
    let line_h = font.line_metrics(pt).height();
    let y = rect.y + (rect.h - line_h).max(0.0) * 0.5;
    cx.push_clip(rect);
    cx.draw_text(
        &shown,
        Point::new(rect.x + ITEM_TEXT_PAD_X, y),
        style,
        color,
    );
    cx.pop_clip();
}
