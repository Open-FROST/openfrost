//! This module delivers a context menu's commands to the widget that opened the menu.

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
    pub fn deliver_to_opener(&mut self, opener: NodeId, ev: Event) -> (Handled, Vec<AppEffect>) {
        let takes_keys = |&index: &usize| !self.is_locked() && self.build.reach.takes_keys(index);
        let found = self.opener_record(opener).filter(takes_keys);
        let Some(index) = found else {
            return (Handled::No, Vec::new());
        };
        let prev_focus = self.focus.current();
        let (handled, out) =
            self.dispatch_along(|root, snap, cx| dispatch_to_record(root, index, snap, cx, &ev));
        (handled, self.finish_handle_event(&ev, out, prev_focus))
    }

    /// `opener_record` names the record of the widget whose id resolves to the live id `opener`
    /// resolves to. Two widgets whose ids resolve to one live id lock the window, so at most one
    /// widget of a published build matches.
    fn opener_record(&self, opener: NodeId) -> Option<usize> {
        let live = self.id_map.resolve_live(opener);
        let records = &self.build.records;
        let matches = |raw: NodeId| self.id_map.resolve_live(raw) == live;
        (0..records.len()).find(|&index| records.raw(index).is_some_and(matches))
    }
}
