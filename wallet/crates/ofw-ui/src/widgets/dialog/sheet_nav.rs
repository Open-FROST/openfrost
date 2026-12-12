//! This module handles keyboard trapping, focus scrolling and cancel actions for
//! [`super::sheet::DialogSheet`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::scroll::{is_descendant_or_self, scroll_to_keep_visible};
use super::sheet::DialogSheet;
use crate::access::{A11ySnapshot, NodeId, NodeIdMap};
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
            return Handled::No;
        }
        if matches!(key, Key::Char(_) | Key::Space) && !mods.ctrl && !mods.cmd {
            return Handled::No;
        }
        if !mods.any() && matches!(key, Key::PageUp | Key::PageDown) {
            if !cx.has_live_capture() {
                let step = (self.geom.viewport_rect.h * 0.8).max(32.0);
                let delta = if key == Key::PageUp { -step } else { step };
                self.scroll_y = (self.scroll_y + delta).clamp(0.0, self.max_scroll());
                cx.request_layout(self);
            }
            return Handled::Yes;
        }
        Handled::Yes
    }

    pub(super) fn resolve_initial_focus(
        &mut self,
        snap: &A11ySnapshot,
        id_map: &NodeIdMap,
        order: &[NodeId],
    ) -> (Option<Option<NodeId>>, bool) {
        if !self.open || !self.needs_initial_focus {
            return (None, false);
        }
        self.needs_initial_focus = false;
        let live_sheet = id_map.resolve_live(self.id);
        let live_heading = id_map.resolve_live(self.heading_id);
        if self.focus_heading_first && order.contains(&live_heading) {
            return (Some(Some(live_heading)), true);
        }
        let first = order
            .iter()
            .copied()
            .find(|&id| id != live_heading && is_descendant_or_self(snap, id, live_sheet));
        let target = first.or_else(|| order.contains(&live_heading).then_some(live_heading));
        (target.map(Some), true)
    }

    pub(super) fn ensure_focused_visible(
        &mut self,
        snap: &A11ySnapshot,
        id_map: &NodeIdMap,
        focused: NodeId,
        bounds: Rect,
    ) -> bool {
        if !self.open || self.geom.viewport_rect.h <= 0.0 {
            return false;
        }
        let live_sheet = id_map.resolve_live(self.id);
        if !is_descendant_or_self(snap, focused, live_sheet) {
            return false;
        }
        let vp = self.geom.viewport_rect.translate(self.window_origin.get());
        let target = if focused == id_map.resolve_live(self.heading_id) {
            self.geom.heading_local
        } else {
            let cy = bounds.y - vp.y + self.scroll_y;
            Rect::new(0.0, cy, bounds.w, bounds.h)
        };
        let next = scroll_to_keep_visible(self.scroll_y, vp.h, self.max_scroll(), target);
        if next.to_bits() == self.scroll_y.to_bits() {
            return false;
        }
        self.scroll_y = next;
        true
    }

    pub(super) fn handle_scroll(
        &mut self,
        cx: &mut EventCx,
        ev: &Event,
        dy: f32,
        at: Point,
    ) -> Handled {
        if cx.has_live_capture() {
            return Handled::Yes;
        }
        let rect = Rect::from_origin_size(self.content_origin(), self.geom.content_size);
        if self.geom.viewport_rect.contains(at)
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
        self.clear_open_geom();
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
        self.clear_open_geom();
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
