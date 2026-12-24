//! This module routes mutable events for [`App`] and wipes text buffers on secure paths.

use std::collections::BTreeSet;

use super::App;
use crate::access::NodeId;
use crate::app_a11y_gate::can_deliver_to;
use crate::app_keyboard::dispatch_targeted;
use crate::app_secure::is_secure_node;
use crate::event::{AppEffect, Event, Handled};

#[cfg(test)]
#[path = "app_wipe_tests.rs"]
mod tests;

/// `EventWipeGuard` wipes `ev` on drop whenever `wipe` stays true, including during a panic unwind.
pub(super) struct EventWipeGuard<'a> {
    pub(super) ev: &'a mut Event,
    pub(super) wipe: bool,
}

impl<'a> EventWipeGuard<'a> {
    pub(super) fn new(ev: &'a mut Event) -> EventWipeGuard<'a> {
        // Default to true so an unexpected unwind always wipes pending text buffers.
        EventWipeGuard { ev, wipe: true }
    }
}

impl Drop for EventWipeGuard<'_> {
    fn drop(&mut self) {
        // Text may be ignored by the target or dropped before it reaches a field.
        if self.wipe
            || matches!(
                self.ev,
                Event::Text(_)
                    | Event::Paste(_)
                    | Event::ImeCommit(_)
                    | Event::ImePreeditRange { .. }
                    | Event::ImeReplace { .. }
                    | Event::ImePreedit { .. }
            )
        {
            self.ev.wipe_text();
        }
    }
}

impl App {
    /// `retire_secure` keeps the ids of secure widgets that the next build drops, so a late event
    /// for one is wiped until the bridge releases its node. An id secure again leaves the set.
    pub(super) fn retire_secure(&mut self, next: &BTreeSet<NodeId>) {
        let gone = self.build.secure_widgets.difference(next).copied();
        self.retired_secure.extend(gone);
        self.retired_secure.retain(|id| !next.contains(id));
    }

    /// `forget_released_secure` drops a retired secure id once the bridge releases its node,
    /// because the bridge delivers nothing to a released node.
    pub(super) fn forget_released_secure(&mut self, released: NodeId) {
        let id_map = &self.id_map;
        self.retired_secure
            .retain(|&id| id != released && id_map.resolve_live(id) != released);
    }

    /// `forget_unheld_secure` drops each retired secure id that names no node the bridge still
    /// holds: no published node and no retired node awaiting release. The bridge sends text only to
    /// the nodes it holds, so such an id would otherwise stay in the set for good. It runs after
    /// every publish and every release, since a publish that destroys no node brings no release.
    pub(super) fn forget_unheld_secure(&mut self) {
        let (id_map, snapshot) = (&self.id_map, &self.snapshot);
        self.retired_secure
            .retain(|&id| id_map.is_retired(id) || snapshot.node(id).is_some());
    }

    /// `targets_secure` reports whether `id`, its live alias or active focus names a secure widget.
    pub(super) fn targets_secure(&self, id: NodeId) -> bool {
        let live = self.id_map.resolve_live(id);
        self.snapshot.is_secure_focus()
            || is_secure_node(&self.snapshot, live)
            || self.build.secure_widgets.contains(&id)
            || self.build.secure_widgets.contains(&live)
            || self.targets_retired_secure(id)
    }

    /// `targets_retired_secure` reports whether `id` or its live alias names a retired secure
    /// widget. A plain node that now holds the id doesn't clear it, because text the platform aimed
    /// at the secure field may still arrive there.
    fn targets_retired_secure(&self, id: NodeId) -> bool {
        let live = self.id_map.resolve_live(id);
        self.retired_secure.contains(&id) || self.retired_secure.contains(&live)
    }

    /// `handle_event_mut` routes `ev` in place. It wipes owned text on every path.
    /// Secure contexts and explicit requests also wipe typed keys.
    pub fn handle_event_mut(&mut self, ev: &mut Event) -> (Handled, Vec<AppEffect>) {
        let sec_before = self.snapshot.is_secure_focus();
        let has_sec_before = !self.build.secure_widgets.is_empty();
        let mut guard = EventWipeGuard::new(ev);
        let prev_focus = self.focus.current();
        let (handled, out) = self.dispatch_input(guard.ev);
        let wipe_req = out.wipe_event;
        let effects = self.finish_handle_event(guard.ev, out, prev_focus);
        let sec_after = self.snapshot.is_secure_focus();
        let has_sec_after = !self.build.secure_widgets.is_empty();
        let unhandled_on_sec = handled == Handled::No && (has_sec_before || has_sec_after);
        guard.wipe = sec_before || sec_after || self.is_locked() || wipe_req || unhandled_on_sec;
        (handled, effects)
    }

    /// `deliver_to_mut` sends `ev` to the owner of `id` in place. It wipes owned text
    /// on every path. Secure contexts and explicit requests also wipe typed keys.
    pub fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> (Handled, Vec<AppEffect>) {
        let sec_before = self.targets_secure(id);
        let has_sec_before = !self.build.secure_widgets.is_empty();
        let mut guard = EventWipeGuard::new(ev);
        if self.is_locked()
            || self.targets_retired_secure(id)
            || !can_deliver_to(&self.snapshot, id)
        {
            guard.wipe = sec_before || self.is_locked() || has_sec_before;
            return (Handled::No, Vec::new());
        }
        let prev_focus = self.focus.current();
        let (handled, out) =
            self.dispatch_along(|root, snap, cx| dispatch_targeted(root, id, snap, cx, guard.ev));
        let wipe_req = out.wipe_event;
        let effects = self.finish_handle_event(guard.ev, out, prev_focus);
        let sec_after = self.targets_secure(id);
        let has_sec_after = !self.build.secure_widgets.is_empty();
        let unhandled_on_sec = handled == Handled::No && (has_sec_before || has_sec_after);
        guard.wipe = sec_before || sec_after || self.is_locked() || wipe_req || unhandled_on_sec;
        (handled, effects)
    }
}
