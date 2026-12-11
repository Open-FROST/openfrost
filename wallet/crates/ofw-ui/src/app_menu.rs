//! This module delivers a context menu's commands to the widget that opened the menu.

use super::wipe::EventWipeGuard;
use super::App;
use crate::access::NodeId;
use crate::app_keyboard::dispatch_to_record;
use crate::event::{AppEffect, Event, Handled};

impl App {
    /// `deliver_to_opener` sends `ev`, a command from a context menu, to the widget that opened
    /// the menu. `opener` is the opener its `AppEffect::ShowMenu` named, which names a widget and
    /// not a node. That widget must still be in the published tree and take keys there, so a
    /// command never reaches a widget behind a modal, below a secure field or on a disabled node.
    /// No other widget gets the command, not even one that publishes a node under the opener's
    /// id. Nothing reaches a widget while the window is locked. A refused command runs nothing and
    /// gives no effects, as `App::deliver_to` does.
    pub fn deliver_to_opener(
        &mut self,
        opener: NodeId,
        mut ev: Event,
    ) -> (Handled, Vec<AppEffect>) {
        self.deliver_to_opener_mut(opener, &mut ev)
    }

    /// `deliver_to_opener_mut` sends `ev` to `opener` in place. It wipes `ev` when a secure
    /// widget, lock, wipe request or unhandled event on a secure screen applies.
    pub fn deliver_to_opener_mut(
        &mut self,
        opener: NodeId,
        ev: &mut Event,
    ) -> (Handled, Vec<AppEffect>) {
        let sec_before = self.targets_secure(opener);
        let has_sec_before = !self.build.secure_widgets.is_empty();
        let mut guard = EventWipeGuard::new(ev);
        let takes_keys = |&index: &usize| !self.is_locked() && self.build.reach.takes_keys(index);
        let Some(index) = self.opener_record(opener).filter(takes_keys) else {
            guard.wipe = sec_before || self.is_locked() || has_sec_before;
            return (Handled::No, Vec::new());
        };
        let prev_focus = self.focus.current();
        let (handled, out) = self
            .dispatch_along(|root, snap, cx| dispatch_to_record(root, index, snap, cx, guard.ev));
        let wipe_req = out.wipe_event;
        let effects = self.finish_handle_event(guard.ev, out, prev_focus);
        let sec_after = self.targets_secure(opener);
        let has_sec_after = !self.build.secure_widgets.is_empty();
        let unhandled_on_sec = handled == Handled::No && (has_sec_before || has_sec_after);
        guard.wipe = sec_before || sec_after || self.is_locked() || wipe_req || unhandled_on_sec;
        (handled, effects)
    }

    /// `opener_record` names the record of the widget whose id resolves to the live id `opener`
    /// resolves to. Two widgets whose ids resolve to one live id lock the window, so at most one
    /// widget of a published build matches.
    fn opener_record(&self, opener: NodeId) -> Option<usize> {
        self.build.records.find_live(opener, &self.id_map)
    }
}
