//! This module routes mutable events for [`App`] and wipes text buffers on secure paths.

use super::App;
use crate::access::NodeId;
use crate::app_a11y_gate::can_deliver_to;
use crate::app_keyboard::dispatch_targeted;
use crate::app_secure::is_secure_node;
use crate::event::{AppEffect, Event, Handled};

/// `EventWipeGuard` wipes `ev` on drop whenever `wipe` stays true, including during a panic unwind.
struct EventWipeGuard<'a> {
    ev: &'a mut Event,
    wipe: bool,
}

impl<'a> EventWipeGuard<'a> {
    fn new(ev: &'a mut Event) -> EventWipeGuard<'a> {
        // Default to true so an unexpected unwind always wipes pending text buffers.
        EventWipeGuard { ev, wipe: true }
    }
}

impl Drop for EventWipeGuard<'_> {
    fn drop(&mut self) {
        if self.wipe {
            self.ev.wipe_text();
        }
    }
}

impl App {
    /// `handle_event_mut` routes `ev` in place and wipes its text buffer when a secure field, a
    /// locked window or a widget wipe request touched the event.
    pub fn handle_event_mut(&mut self, ev: &mut Event) -> (Handled, Vec<AppEffect>) {
        let sec_before = self.snapshot.is_secure_focus();
        let mut guard = EventWipeGuard::new(ev);
        let prev_focus = self.focus.current();
        let (handled, out) = self.dispatch_input(guard.ev);
        let wipe_req = out.wipe_event;
        let effects = self.finish_handle_event(guard.ev, out, prev_focus);
        let sec_after = self.snapshot.is_secure_focus();
        guard.wipe = sec_before || sec_after || self.is_locked() || wipe_req;
        (handled, effects)
    }

    /// `deliver_to_mut` delivers `ev` to the owner of `id` and wipes its text buffer when a secure
    /// field, a locked window or a widget wipe request touched the event.
    pub fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> (Handled, Vec<AppEffect>) {
        let sec_before = self.snapshot.is_secure_focus() || is_secure_node(&self.snapshot, id);
        let mut guard = EventWipeGuard::new(ev);
        if self.is_locked() || !can_deliver_to(&self.snapshot, id) {
            guard.wipe = sec_before || self.is_locked();
            return (Handled::No, Vec::new());
        }
        let prev_focus = self.focus.current();
        let (handled, out) =
            self.dispatch_along(|root, snap, cx| dispatch_targeted(root, id, snap, cx, guard.ev));
        let wipe_req = out.wipe_event;
        let effects = self.finish_handle_event(guard.ev, out, prev_focus);
        let sec_after = self.snapshot.is_secure_focus() || is_secure_node(&self.snapshot, id);
        guard.wipe = sec_before || sec_after || self.is_locked() || wipe_req;
        (handled, effects)
    }
}
