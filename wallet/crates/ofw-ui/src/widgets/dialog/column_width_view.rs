//! This module lays out, paints and builds accessibility nodes for [`super::ColumnWidthDialog`].

use ofw_font::display_safe;

use super::column_width::ColumnWidthDialog;
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::TextStyle;
use crate::widget::{LayoutCx, Widget};
use crate::widgets::icons::paint_warning_triangle;

const GAP: f32 = 10.0;
const BTN_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 12.0;
const MAX_NAME_CHARS: usize = 160;

pub(super) fn format_prompt(raw: &str) -> String {
    let safe = display_safe(raw, MAX_NAME_CHARS);
    if safe.trim().is_empty() {
        "Column width in logical points (16 to 4096)".to_string()
    } else {
        format!("Width for {safe} in logical points (16 to 4096)")
    }
}

impl ColumnWidthDialog {
    pub(super) fn layout_view(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.field.set_invalid(self.shared.invalid.get());
        let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
        let mut y = 0.0_f32;
        let prompt_h = non_neg(cx.line_height(TextStyle::Body));
        self.prompt_rect = Rect::new(0.0, y, max_w, prompt_h);
        y += prompt_h + GAP;
        let f_sz = self.field.layout(cx, Size::new(max_w, max_h));
        self.field_rect = Rect::new(0.0, y, f_sz.w, f_sz.h);
        y += f_sz.h + GAP;
        self.error_rect = if self.shared.error.borrow().is_some() {
            let eh = non_neg(cx.line_height(TextStyle::Small)).max(ICON_SIZE);
            let r = Rect::new(0.0, y, max_w, eh);
            y += eh + GAP;
            r
        } else {
            Rect::ZERO
        };
        let c_sz = self.confirm.layout(cx, Size::new(max_w, max_h));
        let x_sz = self.cancel.layout(cx, Size::new(max_w, max_h));
        let bx = (max_w - c_sz.w - BTN_GAP - x_sz.w).max(0.0);
        self.cancel_rect = Rect::new(bx, y, x_sz.w, x_sz.h);
        self.confirm_rect = Rect::new(bx + x_sz.w + BTN_GAP, y, c_sz.w, c_sz.h);
        self.size = Size::new(max_w, (y + c_sz.h.max(x_sz.h)).min(max_h));
        self.size
    }

    pub(super) fn paint_view(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        cx.draw_text(
            &self.prompt,
            self.prompt_rect.origin(),
            TextStyle::Body,
            theme.ink,
        );
        cx.paint_child(self.field_rect, &self.field);
        if let Some(err) = self.shared.error.borrow().as_deref() {
            let iy = self.error_rect.y + (self.error_rect.h - ICON_SIZE).max(0.0) * 0.5;
            paint_warning_triangle(cx, Rect::new(0.0, iy, ICON_SIZE, ICON_SIZE), theme.wait);
            let at = Point::new(ICON_SIZE + 5.0, self.error_rect.y);
            cx.draw_text(err, at, TextStyle::Small, theme.ink);
        }
        cx.paint_child(self.cancel_rect, &self.cancel);
        cx.paint_child(self.confirm_rect, &self.confirm);
    }

    pub(super) fn build_view_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let root = A11yNode::new(
            self.id,
            Role::Group,
            "Set column width",
            builder.bounds(self.size),
        );
        Some(builder.with_node(root, |b| self.emit_children_a11y(b)))
    }

    fn emit_children_a11y(&self, b: &mut A11yBuilder) {
        self.emit_prompt_a11y(b);
        b.with_origin(self.field_rect.origin(), |b| {
            let _ = b.build_child(&self.field);
        });
        self.emit_error_a11y(b);
        b.with_origin(self.cancel_rect.origin(), |b| {
            let _ = b.build_child(&self.cancel);
        });
        b.with_origin(self.confirm_rect.origin(), |b| {
            let _ = b.build_child(&self.confirm);
        });
    }

    fn emit_prompt_a11y(&self, b: &mut A11yBuilder) {
        let pid = b.id_for_key(A11yKey::model("ofw-ui:col-width-prompt", self.id.raw()));
        let bounds = self.prompt_rect.translate(b.origin());
        let mut p = A11yNode::new(pid, Role::Text, String::new(), bounds);
        p.value = Some(A11yValue::Text(self.prompt.clone()));
        b.add_leaf(p);
    }

    fn emit_error_a11y(&self, b: &mut A11yBuilder) {
        let Some(err) = self.shared.error.borrow().clone() else {
            return;
        };
        let eid = b.id_for_key(A11yKey::model("ofw-ui:col-width-err", self.id.raw()));
        let bounds = self.error_rect.translate(b.origin());
        let mut e = A11yNode::new(eid, Role::Text, "Width error", bounds);
        e.value = Some(A11yValue::Text(err));
        b.add_leaf(e);
    }
}
