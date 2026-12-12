//! This module holds internal open, focus-restoration and geometry state for [`super::MenuLayer`].

use super::MenuCommandOut;
use crate::access::{NodeId, NodeIdMap};
use crate::geometry::Size;

#[derive(Default)]
pub(super) struct LayerState {
    pub(super) open: bool,
    pub(super) opener: Option<NodeId>,
    pub(super) restore_focus: Option<NodeId>,
    pub(super) explicit_restore: bool,
    pub(super) needs_initial_focus: bool,
    pub(super) pending_cmd: Option<MenuCommandOut>,
    pub(super) pending_focus: Option<Option<NodeId>>,
    pub(super) size: Size,
}

impl LayerState {
    pub(super) fn mark_open(
        &mut self,
        opener: Option<NodeId>,
        restore_focus: Option<NodeId>,
        explicit_restore: bool,
    ) {
        self.opener = opener;
        self.restore_focus = restore_focus;
        self.explicit_restore = explicit_restore;
        self.open = true;
        self.needs_initial_focus = true;
        self.pending_cmd = None;
    }

    pub(super) fn mark_closed(&mut self) -> Option<NodeId> {
        self.open = false;
        self.needs_initial_focus = false;
        self.opener = None;
        self.restore_focus.take()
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
