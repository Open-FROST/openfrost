//! This module lays out, paints and builds accessibility nodes for [`super::ColumnWidthDialog`].

use crate::access_escape::paint_label;
use ofw_font::wrap;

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
const MAX_NAME_CHARS: usize = 120;

pub(super) fn format_prompt(raw: &str, range: Option<(u32, u32)>) -> String {
    prompt_for(paint_label(raw, MAX_NAME_CHARS).into(), range).into_string()
}

fn prompt_for(safe: crate::A11yText, range: Option<(u32, u32)>) -> crate::A11yText {
    let Some((min_w, max_w)) = range else {
        return if safe.trim().is_empty() {
            "No whole-point width fits the allowed column range.".into()
        } else {
            safe.surround("No whole-point width fits ", ".")
        };
    };
    if safe.trim().is_empty() {
        format!("Column width in logical points ({min_w} to {max_w})").into()
    } else {
        safe.surround(
            "Width for ",
            &format!(" in logical points ({min_w} to {max_w})"),
        )
    }
}

impl ColumnWidthDialog {
    pub(super) fn layout_view(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.sync_from_field();
        self.sync_field_invalid();
        let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
        let mut y = self.layout_prompt(cx, max_w);
        let f_sz = self.field.layout(cx, Size::new(max_w, max_h));
        self.field_rect = Rect::new(0.0, y, f_sz.w, f_sz.h);
        y += f_sz.h + GAP;
        y = self.layout_error(cx, max_w, y);
        let end_y = self.layout_buttons(cx, max_w, max_h, y);
        self.size = Size::new(max_w, end_y.min(max_h));
        self.size
    }

    fn layout_prompt(&mut self, cx: &LayoutCx, max_w: f32) -> f32 {
        let pt = cx.theme().font_size(TextStyle::Body);
        self.prompt_lines = wrap(
            cx.fonts().for_style(TextStyle::Body),
            &self.prompt,
            pt,
            max_w.max(1.0),
        );
        let h = self.prompt_lines.len().max(1) as f32 * non_neg(cx.line_height(TextStyle::Body));
        self.prompt_rect = Rect::new(0.0, 0.0, max_w, h);
        h + GAP
    }

    fn layout_error(&mut self, cx: &LayoutCx, max_w: f32, y: f32) -> f32 {
        let Some(err) = self.shared.error.borrow().clone() else {
            self.error_lines.clear();
            self.error_rect = Rect::ZERO;
            return y;
        };
        let pt = cx.theme().font_size(TextStyle::Small);
        let text_w = (max_w - ICON_SIZE - 5.0).max(1.0);
        self.error_lines = wrap(cx.fonts().for_style(TextStyle::Small), &err, pt, text_w);
        let lh = non_neg(cx.line_height(TextStyle::Small));
        let eh = (self.error_lines.len().max(1) as f32 * lh).max(ICON_SIZE);
        self.error_rect = Rect::new(0.0, y, max_w, eh);
        y + eh + GAP
    }

    fn layout_buttons(&mut self, cx: &mut LayoutCx, max_w: f32, max_h: f32, y: f32) -> f32 {
        let c_sz = self.confirm.layout(cx, Size::new(max_w, max_h));
        let x_sz = self.cancel.layout(cx, Size::new(max_w, max_h));
        if x_sz.w + BTN_GAP + c_sz.w <= max_w {
            let bx = (max_w - c_sz.w - BTN_GAP - x_sz.w).max(0.0);
            self.cancel_rect = Rect::new(bx, y, x_sz.w, x_sz.h);
            self.confirm_rect = Rect::new(bx + x_sz.w + BTN_GAP, y, c_sz.w, c_sz.h);
            return y + c_sz.h.max(x_sz.h);
        }
        self.cancel_rect = Rect::new(0.0, y, x_sz.w.min(max_w), x_sz.h);
        let cy = y + x_sz.h + BTN_GAP;
        self.confirm_rect = Rect::new(0.0, cy, c_sz.w.min(max_w), c_sz.h);
        cy + c_sz.h
    }

    pub(super) fn paint_view(&self, cx: &mut PaintCx) {
        if self.size.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let p_lh = line_h(cx, TextStyle::Body);
        for (i, line) in self.prompt_lines.iter().enumerate() {
            let at = Point::new(self.prompt_rect.x, self.prompt_rect.y + i as f32 * p_lh);
            cx.draw_text(line, at, TextStyle::Body, theme.ink);
        }
        cx.paint_child(self.field_rect, &self.field);
        self.paint_error(cx);
        cx.paint_child(self.cancel_rect, &self.cancel);
        cx.paint_child(self.confirm_rect, &self.confirm);
    }

    fn paint_error(&self, cx: &mut PaintCx) {
        if self.error_lines.is_empty()
            || self.shared.error.borrow().is_none()
            || self.field.edit_epoch() != self.last_epoch.get()
        {
            return;
        }
        let theme = *cx.theme();
        let e_lh = line_h(cx, TextStyle::Small);
        let iy = self.error_rect.y + (e_lh - ICON_SIZE).max(0.0) * 0.5;
        paint_warning_triangle(cx, Rect::new(0.0, iy, ICON_SIZE, ICON_SIZE), theme.wait);
        for (i, line) in self.error_lines.iter().enumerate() {
            let at = Point::new(ICON_SIZE + 5.0, self.error_rect.y + i as f32 * e_lh);
            cx.draw_text(line, at, TextStyle::Small, theme.ink);
        }
    }

    pub(super) fn build_view_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.sync_from_field();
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
        let name = crate::access_escape::a11y_name("", &self.column_name, MAX_NAME_CHARS);
        p.value = Some(A11yValue::Text(prompt_for(name, self.shared.range.get())));
        b.add_leaf(p);
    }

    fn emit_error_a11y(&self, b: &mut A11yBuilder) {
        let Some(err) = self.shared.error.borrow().clone() else {
            return;
        };
        let bounds = self.error_rect.translate(b.origin());
        let mut e = A11yNode::new(self.error_id, Role::Text, "Width error", bounds);
        e.value = Some(A11yValue::Text(err.into()));
        b.add_leaf(e);
    }
}

fn line_h(cx: &PaintCx, style: TextStyle) -> f32 {
    let pt = cx.theme().font_size(style);
    cx.fonts().for_style(style).line_metrics(pt).height()
}
