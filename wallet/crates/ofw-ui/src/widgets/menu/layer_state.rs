//! This module holds internal open, focus-restoration and geometry state for [`super::MenuLayer`].

use super::MenuCommandOut;
use crate::access::{NodeId, NodeIdMap};
use crate::geometry::{Point, Size};

/// `LayerState` owns the popup's open state: the opener, the anchor and the id of the menu that
/// took focus. The layer reapplies them to whatever menu it hosts.
#[derive(Default)]
pub(super) struct LayerState {
    pub(super) open: bool,
    pub(super) opener: Option<NodeId>,
    /// This field remembers the opener of the last close until the next opening.
    closed_opener: Option<NodeId>,
    pub(super) anchor: Point,
    pub(super) focused_menu: Option<NodeId>,
    pub(super) restore_focus: Option<NodeId>,
    pub(super) explicit_restore: bool,
    pub(super) needs_initial_focus: bool,
    pub(super) pending_cmd: Option<MenuCommandOut>,
    pub(super) pending_focus: Option<Option<NodeId>>,
    pub(super) size: Size,
}

impl LayerState {
    /// `mark_open` records a new opening. A restoration that an earlier close queued in the same
    /// turn is superseded, because the popup takes focus again. When the popup reopens for the
    /// opener it is open for, or just closed for, it keeps the stop it learned, unless the caller
    /// names one.
    pub(super) fn mark_open(
        &mut self,
        opener: Option<NodeId>,
        anchor: Point,
        restore_focus: Option<NodeId>,
        explicit_restore: bool,
    ) {
        let learned = self.learned_stop(opener);
        (self.opener, self.anchor) = (opener, anchor);
        self.restore_focus = learned.filter(|_| !explicit_restore).or(restore_focus);
        self.explicit_restore = explicit_restore;
        self.open = true;
        self.needs_initial_focus = true;
        self.focused_menu = None;
        self.pending_cmd = None;
        self.pending_focus = None;
    }

    /// `learned_stop` gives the stop the popup learned for `opener`: the one it holds while open
    /// for that opener, unless a caller named it, or the one a close for that opener queued in this
    /// turn.
    fn learned_stop(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        let closed_for = self.closed_opener.take();
        let stop = if self.open {
            let learned = self.opener == opener && !self.explicit_restore;
            self.restore_focus.filter(|_| learned)
        } else {
            self.pending_focus
                .flatten()
                .filter(|_| closed_for == opener)
        };
        stop.filter(|_| opener.is_some())
    }

    pub(super) fn mark_closed(&mut self) -> Option<NodeId> {
        self.open = false;
        self.needs_initial_focus = false;
        self.closed_opener = self.opener.take();
        self.focused_menu = None;
        self.restore_focus.take()
    }

    /// `track_menu` notes the id of the hosted menu while open. A menu with a new id, such as one
    /// that replaced the popup through `menu_mut`, takes focus as the first one did.
    pub(super) fn track_menu(&mut self, menu_id: NodeId) {
        if self.open && self.focused_menu != Some(menu_id) {
            self.focused_menu = Some(menu_id);
            self.needs_initial_focus = true;
        }
    }

    pub(super) fn capture_opener_stop(
        &mut self,
        prev_focus: NodeId,
        owner_raw: NodeId,
        owner_live: NodeId,
        id_map: &NodeIdMap,
    ) {
        if !self.open || !self.needs_initial_focus || self.explicit_restore {
            return;
        }
        if let Some(op) = self.opener {
            if op == owner_raw || id_map.resolve_live(op) == owner_live {
                self.restore_focus = Some(prev_focus);
            }
        }
    }
}
