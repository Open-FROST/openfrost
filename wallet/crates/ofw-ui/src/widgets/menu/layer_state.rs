//! This module holds internal open, focus-restoration and geometry state for [`super::MenuLayer`].

use super::MenuCommandOut;
use crate::access::{NodeId, NodeIdMap};
use crate::app_focus::{same_widget, RestoreTarget};
use crate::geometry::{Point, Size};

/// `LayerState` owns the popup's open state: the opener, the anchor and the id of the menu that
/// took focus. The layer reapplies them to whatever menu it hosts.
#[derive(Default)]
pub(super) struct LayerState {
    pub(super) open: bool,
    pub(super) overlay: crate::app_overlay::OverlayState,
    pub(super) opener: Option<NodeId>,
    /// This field remembers the opener of the last close until the next opening.
    closed_opener: Option<NodeId>,
    /// This field holds the return stop of an opening that a new one replaced, until
    /// `settle_held` can tell whether both name one widget.
    held: Option<Held>,
    pub(super) anchor: Point,
    pub(super) focused_menu: Option<NodeId>,
    pub(super) restore_focus: Option<NodeId>,
    pub(super) explicit_restore: bool,
    pub(super) needs_initial_focus: bool,
    pub(super) pending_cmd: Option<MenuCommandOut>,
    pub(super) closed_stop: Option<Option<NodeId>>,
    pub(super) size: Size,
}

/// `Held` is the opener and the return stop of an opening that a new one replaced, and whether a
/// caller named that stop. A named stop may be `None`, focus nowhere.
#[derive(Clone, Copy)]
struct Held {
    opener: NodeId,
    stop: Option<NodeId>,
    named: bool,
}

impl LayerState {
    /// `mark_open` records a new opening. A restoration that an earlier close queued in the same
    /// turn is superseded, because the popup takes focus again. When the popup reopens for the
    /// opener it is open for, or just closed for, it keeps the stop it holds, learned or named,
    /// unless the caller names one. A named stop stays named, so the opening learns no other.
    pub(super) fn mark_open(
        &mut self,
        opener: Option<NodeId>,
        anchor: Point,
        restore_focus: Option<NodeId>,
        explicit_restore: bool,
    ) {
        if !self.open {
            self.overlay.begin();
        }
        let replaced = self.replaced_stop();
        self.held = self.held.take().or(replaced).filter(|_| !explicit_restore);
        (self.opener, self.anchor) = (opener, anchor);
        (self.restore_focus, self.explicit_restore) = (restore_focus, explicit_restore);
        self.open = true;
        self.settle_held(None);
        self.needs_initial_focus = true;
        self.focused_menu = None;
        self.pending_cmd = None;
        self.closed_stop = None;
    }

    /// `replaced_stop` gives the stop of the opening a new one replaces: the popup's own while it
    /// is open, or the one a close queued in this turn.
    fn replaced_stop(&mut self) -> Option<Held> {
        let closed_for = self.closed_opener.take();
        let (opener, stop) = if self.open {
            (self.opener, Some(self.restore_focus))
        } else {
            (closed_for, self.closed_stop)
        };
        let named = self.explicit_restore;
        opener.zip(stop).map(|(opener, stop)| Held {
            opener,
            stop,
            named,
        })
    }

    /// `settle_held` keeps the held stop when its opener and the popup's opener name one widget,
    /// as `same_widget` tells with `ids`. Once `ids` can tell, the held stop goes either way.
    fn settle_held(&mut self, ids: Option<&NodeIdMap>) {
        let Some(held) = self.held else {
            return;
        };
        let same = self.open
            && self
                .opener
                .is_some_and(|op| same_widget(op, held.opener, ids));
        if same {
            (self.restore_focus, self.explicit_restore) = (held.stop, held.named);
        }
        if same || ids.is_some() {
            self.held = None;
        }
    }

    pub(super) fn mark_closed(&mut self) -> Option<NodeId> {
        self.overlay.close();
        self.open = false;
        self.needs_initial_focus = false;
        self.held = None;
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

    /// `sync_restore` settles the held stop with `ids`, then lets an opening that takes focus
    /// learn the stop `focus` names, a focused node and the widget that owns it, when that widget
    /// is the opener and no caller named a stop.
    pub(super) fn sync_restore(&mut self, focus: Option<(NodeId, NodeId)>, ids: &NodeIdMap) {
        self.settle_held(Some(ids));
        let Some((stop, owner)) = focus else {
            return;
        };
        if !self.open || !self.needs_initial_focus || self.explicit_restore {
            return;
        }
        if self
            .opener
            .is_some_and(|op| same_widget(op, owner, Some(ids)))
        {
            self.restore_focus = Some(stop);
        }
    }

    pub(super) fn target(&self) -> Option<RestoreTarget> {
        if self.explicit_restore {
            return Some(
                self.restore_focus
                    .map_or(RestoreTarget::ExplicitClear, RestoreTarget::Node),
            );
        }
        Some(RestoreTarget::OpenerOwned {
            opener_widget: self.opener?,
            stop: self.restore_focus?,
        })
    }
}
