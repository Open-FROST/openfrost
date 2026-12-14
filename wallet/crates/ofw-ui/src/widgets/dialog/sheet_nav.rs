//! This module handles keyboard trapping, focus scrolling and cancel actions for
//! [`super::sheet::DialogSheet`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::scroll::{is_descendant_or_self, scroll_to_keep_visible, Reveal};
use super::sheet::DialogSheet;
use crate::access::{A11ySnapshot, NodeId, NodeIdMap};
use crate::action_scope::run_with_action_cx;
use crate::event::{Event, Handled, Key, Mods};
use crate::event_cx::Entry;
use crate::geometry::{Point, Rect};
use crate::widget::EventCx;

/// `EDGE_SLACK` absorbs float rounding when a target sits exactly on a viewport edge.
const EDGE_SLACK: f32 = 0.5;

/// `FocusSeen` remembers where the last publish found the focus target, in content space, and
/// whether the viewport showed all of it.
#[derive(Clone, Copy)]
pub(super) struct FocusSeen {
    id: NodeId,
    rect: Rect,
    shown: bool,
}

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

    /// `ensure_focused_visible` keeps the focus target in the viewport: the focused node, or the
    /// active descendant of a focused composite such as a menu or a rail. `reveal` says when it
    /// scrolls. A reflow scrolls only when it moved a target that the viewport showed, so a wheel
    /// scroll that left the target out of view stays put. Every mode notes where the target is.
    pub(super) fn ensure_focused_visible(
        &mut self,
        snap: &A11ySnapshot,
        id_map: &NodeIdMap,
        focused: NodeId,
        reveal: Reveal,
    ) -> bool {
        let Some((id, target)) = self.focus_target(snap, id_map, focused) else {
            self.focus_seen = None;
            return false;
        };
        let seen = self.focus_seen;
        let fresh = seen.is_none_or(|s| s.id != id);
        let reflowed = seen.is_some_and(|s| s.id == id && s.shown && s.rect != target);
        let before = self.scroll_y;
        if reveal.scrolls(fresh, reflowed) {
            let vp_h = self.geom.viewport_rect.h;
            self.scroll_y = scroll_to_keep_visible(before, vp_h, self.max_scroll(), target);
        }
        let shown = self.shows(target);
        self.focus_seen = Some(FocusSeen {
            id,
            rect: target,
            shown,
        });
        self.scroll_y.to_bits() != before.to_bits()
    }

    /// `focus_target` gives the node to keep in view and its rect in content space, or `None`
    /// when the open sheet does not hold the focus.
    fn focus_target(
        &self,
        snap: &A11ySnapshot,
        id_map: &NodeIdMap,
        focused: NodeId,
    ) -> Option<(NodeId, Rect)> {
        let live_sheet = id_map.resolve_live(self.id);
        if !self.open || self.geom.viewport_rect.h <= 0.0 {
            return None;
        }
        if !is_descendant_or_self(snap, focused, live_sheet) {
            return None;
        }
        if focused == id_map.resolve_live(self.heading_id) {
            return Some((focused, self.geom.heading_local));
        }
        let active = snap
            .node(focused)
            .and_then(|n| n.relations.active_descendant);
        let id = active
            .filter(|&a| snap.node(a).is_some())
            .unwrap_or(focused);
        let bounds = snap.node(id)?.bounds;
        let vp = self.geom.viewport_rect.translate(self.window_origin.get());
        let y = bounds.y - vp.y + self.scroll_y;
        Some((id, Rect::new(0.0, y, bounds.w, bounds.h)))
    }

    /// `shows` reports whether the viewport shows all of `target`, a rect in content space.
    fn shows(&self, target: Rect) -> bool {
        let bottom = self.scroll_y + self.geom.viewport_rect.h;
        target.y >= self.scroll_y - EDGE_SLACK && target.bottom() <= bottom + EDGE_SLACK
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
