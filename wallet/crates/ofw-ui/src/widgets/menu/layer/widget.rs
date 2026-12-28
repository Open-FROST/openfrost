use super::*;

impl Widget for MenuLayer {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.adopt_menu();
        let clamped = Size::new(non_neg(max.w), non_neg(max.h));
        let bg_sz = self.background.layout(cx, clamped);
        let menu_max = if cx.is_dialog_content() {
            let h = non_neg(bg_sz.h).max(MIN_DIALOG_MENU_HEIGHT);
            Size::new(clamped.w, h.min(clamped.h))
        } else {
            clamped
        };
        let menu_sz = self.menu.layout(cx, menu_max);
        self.st.size = if cx.is_dialog_content() {
            Size::new(
                bg_sz.w.max(menu_sz.w).min(clamped.w),
                bg_sz.h.max(menu_sz.h).min(clamped.h),
            )
        } else {
            clamped
        };
        self.st.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.menu.enforce_popup(self.st.open);
        let bounds = Rect::from_origin_size(Point::ZERO, self.st.size);
        cx.paint_child(bounds, self.background.as_ref());
        if self.st.open {
            cx.paint_child(bounds, &self.menu);
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        self.sync_menu_close();
        self.adopt_menu();
        if self.st.open {
            return event_point(ev).map_or(Handled::No, |at| self.handle_open_pointer(cx, ev, at));
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.st.size);
        event_point(ev).map_or(Handled::No, |_| {
            cx.dispatch_child(bounds, self.background.as_mut(), ev)
        })
    }

    /// A closed menu stays placed: `enforce_popup` hides it, so it publishes no node, and the
    /// effects its last command queued still drain from a completed widget.
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.menu.enforce_popup(self.st.open);
        let _ = builder.build_child(self.background.as_ref());
        let _ = builder.build_child(&self.menu);
        None
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    /// The menu stays listed while closed, because closing during a drain must not strand the
    /// effects, announcements and focus request its command queued on itself.
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.background.as_ref(), &self.menu]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.background.as_mut(), &mut self.menu]
    }
}
