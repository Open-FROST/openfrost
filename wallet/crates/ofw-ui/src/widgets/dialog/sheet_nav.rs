//! This module handles keyboard trapping, focus scrolling and cancel actions for
//! [`super::sheet::DialogSheet`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::scroll::{collect_focus_stops, scroll_to_keep_visible};
use super::sheet::DialogSheet;
use crate::access::NodeId;
use crate::action_scope::run_with_action_cx;
use crate::event::{Event, Handled, Key, Mods};
use crate::event_cx::Entry;
use crate::geometry::{Point, Rect};
use crate::widget::EventCx;

impl DialogSheet {
    pub(super) fn handle_key(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if key == Key::Escape {
            self.cancel_in_event(cx);
            return Handled::Yes;
        }
        if key == Key::Tab && !mods.ctrl && !mods.alt && !mods.cmd {
            return self.handle_tab(cx, mods.shift);
        }
        if !mods.any() && matches!(key, Key::PageUp | Key::PageDown) {
            let step = (self.viewport_rect.h * 0.8).max(32.0);
            let delta = if key == Key::PageUp { -step } else { step };
            self.scroll_y = (self.scroll_y + delta).clamp(0.0, self.max_scroll());
            cx.request_layout(self);
            return Handled::Yes;
        }
        Handled::Yes
    }

    fn collect_tab_stops(&self) -> Vec<(NodeId, Option<Rect>)> {
        let mut stops = Vec::new();
        if self.heading_is_focusable() {
            stops.push((self.heading_id, None));
        }
        let mut inner = Vec::new();
        let bounds = Rect::from_origin_size(Point::ZERO, self.content_size);
        collect_focus_stops(self.content.as_ref(), bounds, &mut inner);
        stops.extend(inner.into_iter().map(|(id, r)| (id, Some(r))));
        stops
    }

    fn handle_tab(&mut self, cx: &mut EventCx, backwards: bool) -> Handled {
        let stops = self.collect_tab_stops();
        if stops.is_empty() {
            return Handled::Yes;
        }
        let cur = stops.iter().position(|(id, _)| cx.is_focused(self, *id));
        let next_idx = match cur {
            Some(i) if backwards => (i + stops.len() - 1) % stops.len(),
            Some(i) => (i + 1) % stops.len(),
            None if backwards => stops.len() - 1,
            None => 0,
        };
        let (target, rect_opt) = stops[next_idx];
        let next_scroll = rect_opt.map_or(0.0, |r| {
            scroll_to_keep_visible(self.scroll_y, self.viewport_rect.h, self.max_scroll(), r)
        });
        if next_scroll.to_bits() != self.scroll_y.to_bits() {
            self.scroll_y = next_scroll;
            cx.request_layout(self);
        }
        cx.request_focus(self, Some(target));
        cx.request_redraw(self);
        Handled::Yes
    }

    pub(super) fn handle_scroll(
        &mut self,
        cx: &mut EventCx,
        ev: &Event,
        dy: f32,
        at: Point,
    ) -> Handled {
        let rect = Rect::from_origin_size(self.content_origin(), self.content_size);
        if self.viewport_rect.contains(at)
            && cx
                .dispatch_child(rect, self.content.as_mut(), ev)
                .is_handled()
        {
            return Handled::Yes;
        }
        if dy.is_finite() {
            let next = (self.scroll_y + dy).clamp(0.0, self.max_scroll());
            if next.to_bits() != self.scroll_y.to_bits() {
                self.scroll_y = next;
                cx.request_layout(self);
            }
        }
        Handled::Yes
    }

    pub(super) fn cancel_in_event(&mut self, cx: &mut EventCx) {
        self.open = false;
        self.scroll_y = 0.0;
        let opener = self.opener.take();
        cx.request_focus(self, opener);
        if let Some(mut cb) = self.on_cancel.take() {
            let res = catch_unwind(AssertUnwindSafe(|| cb(self, cx)));
            self.on_cancel = Some(cb);
            if let Err(payload) = res {
                resume_unwind(payload);
            }
        }
        cx.request_layout(self);
    }

    pub(super) fn cancel_from_a11y(&mut self) {
        self.open = false;
        self.scroll_y = 0.0;
        self.pending_focus = Some(self.opener.take());
        let Some(mut cb) = self.on_cancel.take() else {
            return;
        };
        let (entry, theme) = (Entry::of(0, self), self.last_theme);
        let res = catch_unwind(AssertUnwindSafe(|| {
            run_with_action_cx(entry, theme, |cx| cb(self, cx))
        }));
        self.on_cancel = Some(cb);
        match res {
            Ok(out) => {
                self.pending_effects
                    .extend(out.effects.into_iter().map(|t| t.effect));
                self.pending_a11y.extend(out.a11y_events);
                if let Some(req) = out.focus_request {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }
}
