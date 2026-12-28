//! Replay opener changes once the window can identify aliases.

use crate::app_focus::{same_widget, RestoreTarget};
use crate::{NodeId, NodeIdMap};

#[derive(Clone, Copy)]
pub(super) enum PopupTransition {
    Open {
        opener: Option<NodeId>,
        restore: Option<NodeId>,
        explicit: bool,
    },
    Close,
}

#[derive(Clone, Copy)]
struct Return {
    opener: Option<NodeId>,
    stop: Option<NodeId>,
    named: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Replay {
    settled: Option<Return>,
    // A callback may close before the drains and layout may reopen later in this turn.
    turn_closed: Option<Return>,
}

impl Replay {
    pub(super) fn apply(&mut self, transition: PopupTransition, ids: Option<&NodeIdMap>) {
        let PopupTransition::Open {
            opener,
            restore,
            explicit,
        } = transition
        else {
            self.turn_closed = self.settled.take();
            return;
        };
        let previous = self.settled.take().or(self.turn_closed.take());
        self.settled = previous
            .filter(|old| {
                !explicit
                    && old
                        .opener
                        .zip(opener)
                        .is_some_and(|(a, b)| same_widget(a, b, ids))
            })
            .or(Some(Return {
                opener,
                stop: restore,
                named: explicit,
            }));
    }

    pub(super) fn learn(&mut self, focus: Option<(NodeId, NodeId)>, ids: &NodeIdMap) {
        let (Some(current), Some((stop, owner))) = (&mut self.settled, focus) else {
            return;
        };
        if !current.named
            && current
                .opener
                .is_some_and(|op| same_widget(op, owner, Some(ids)))
        {
            current.stop = Some(stop);
        }
    }

    pub(super) fn preview(mut self, transitions: &[PopupTransition]) -> Option<NodeId> {
        for &transition in transitions {
            self.apply(transition, None);
        }
        self.settled?.stop
    }

    pub(super) fn target(&self) -> Option<RestoreTarget> {
        let current = self.settled?;
        if current.named {
            return Some(
                current
                    .stop
                    .map_or(RestoreTarget::ExplicitClear, RestoreTarget::Node),
            );
        }
        Some(RestoreTarget::OpenerOwned {
            opener_widget: current.opener?,
            stop: current.stop?,
        })
    }

    pub(super) fn finish_turn(&mut self) {
        self.turn_closed = None;
    }
}
