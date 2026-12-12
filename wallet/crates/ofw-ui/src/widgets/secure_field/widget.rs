//! This module implements [`Widget`] for [`SecureTextField`].

use super::{SecureTextField, DEFAULT_WIDTH, PAD_Y};
use crate::access::{A11yAction, A11yBuilder, A11yEvent, A11yResult, A11yValue, NodeId};
use crate::event::{AppEffect, Event, Handled};
use crate::geometry::{non_neg, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

impl Widget for SecureTextField {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_font_pt = cx.theme().font_size(TextStyle::Body);
        let max_w = non_neg(max.w);
        let max_h = non_neg(max.h);
        let line_h = non_neg(cx.line_height(TextStyle::Body));
        let w = if self.fill_width {
            max_w
        } else {
            self.preferred_width.unwrap_or(DEFAULT_WIDTH).min(max_w)
        };
        let h = (line_h + PAD_Y * 2.0).max(DEFAULT_TARGET_SIZE).min(max_h);
        self.size = Size::new(w, h);
        let font = cx.fonts().for_style(TextStyle::Body);
        self.sync_scroll(font, self.last_font_pt);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_field(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        Some(self.build_a11y_node(builder))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        self.perform_a11y_action(id, action, value)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }

    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.pending_effects)
    }

    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.pending_a11y)
    }
}
