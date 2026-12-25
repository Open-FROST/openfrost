//! The layer owns the popup geometry and command routing even when the hosted menu changes.

use super::layer_settle::{PopupTransition, Replay};
use super::MenuCommandOut;
use crate::app_overlay::OverlayState;
use crate::{NodeId, NodeIdMap, Point, Size};

#[derive(Default)]
pub(super) struct LayerState {
    pub(super) open: bool,
    pub(super) overlay: OverlayState,
    pub(super) opener: Option<NodeId>,
    pub(super) anchor: Point,
    focused_menu: Option<NodeId>,
    pub(super) needs_initial_focus: bool,
    pub(super) pending_cmd: Option<MenuCommandOut>,
    pub(super) size: Size,
    pub(super) replay: Replay,
    transitions: Vec<PopupTransition>,
}

impl LayerState {
    pub(super) fn mark_open(
        &mut self,
        opener: Option<NodeId>,
        anchor: Point,
        restore: Option<NodeId>,
        explicit: bool,
    ) {
        if !self.open {
            self.overlay.begin();
        }
        let repeated = matches!(
            self.transitions.last(),
            Some(PopupTransition::Open { opener: old, explicit: false, .. }) if *old == opener
        );
        if explicit || !repeated {
            self.transitions.push(PopupTransition::Open {
                opener,
                restore,
                explicit,
            });
        }
        (self.opener, self.anchor) = (opener, anchor);
        self.open = true;
        self.needs_initial_focus = true;
        self.focused_menu = None;
        self.pending_cmd = None;
    }

    pub(super) fn preview(&self) -> Option<NodeId> {
        self.replay.preview(&self.transitions)
    }

    pub(super) fn mark_closed(&mut self) {
        self.transitions.push(PopupTransition::Close);
        self.open = false;
        self.needs_initial_focus = false;
        self.opener = None;
        self.focused_menu = None;
    }

    /// A replacement menu takes focus without starting a new popup opening.
    pub(super) fn track_menu(&mut self, menu_id: NodeId) {
        if self.focused_menu != Some(menu_id) {
            self.focused_menu = Some(menu_id);
            self.needs_initial_focus = true;
        }
    }

    pub(super) fn sync_restore(&mut self, focus: Option<(NodeId, NodeId)>, ids: &NodeIdMap) {
        let closing = !self.open && !self.transitions.is_empty();
        for transition in self.transitions.drain(..) {
            self.replay.apply(transition, Some(ids));
        }
        if closing {
            // A refresh that never reached the screen cannot redirect the return.
            self.overlay.close();
        } else if self.needs_initial_focus {
            self.replay.learn(focus, ids);
        }
    }
}
