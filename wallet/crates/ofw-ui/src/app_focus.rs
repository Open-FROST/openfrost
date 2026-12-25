//! One ordered focus decision per publish, after sealing and modal isolation.

mod intents;
mod restore;
pub(crate) use intents::{Explicit, Intents, Queued, TabMove};

use crate::app_a11y::BuildRecord;
use crate::app_overlay::Overlays;
use crate::focus::is_active_modal;
use crate::{A11ySnapshot, FocusManager, NodeId, NodeIdMap, Widget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModalInstance {
    pub(crate) id: NodeId,
    pub(crate) gen: u64,
}

pub(crate) fn same_widget(a: NodeId, b: NodeId, ids: Option<&NodeIdMap>) -> bool {
    a == b
        || ids.is_some_and(|ids| ids.resolve_live(a) == ids.resolve_live(b) || ids.same_key(a, b))
}

pub(crate) fn same_modal_instance(a: ModalInstance, b: ModalInstance, ids: &NodeIdMap) -> bool {
    a.gen == b.gen && same_widget(a.id, b.id, Some(ids))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestoreTarget {
    Node(NodeId),
    OpenerOwned { opener_widget: NodeId, stop: NodeId },
    ExplicitClear,
}

#[derive(Clone, Copy)]
pub(crate) struct CloseRestore {
    pub(crate) modal: ModalInstance,
    pub(crate) target: RestoreTarget,
    pub(crate) origin: Option<ReturnOrigin>,
}

#[derive(Clone, Copy)]
pub(crate) enum ReturnOrigin {
    /// The previous traversal order places this stop in one particular modal.
    Published(ModalInstance),
    /// A named stop can be outside the order, even behind more than one modal.
    Below(ModalInstance),
}

#[derive(Default)]
pub(crate) struct FocusHistory {
    pub(crate) prev_modals: Vec<ModalInstance>,
    pub(crate) prev_modal: Option<ModalInstance>,
    prev_order: Vec<NodeId>,
    /// Keep the published owner through any intermediate scroll build.
    pub(crate) prev_focus: Option<(NodeId, NodeId)>,
    pub(crate) explicit_clear: bool,
    /// Only panic recovery may finish a traversal interrupted before the focus decision.
    pub(crate) interrupted_tab: Option<TabMove>,
}

pub(crate) struct Turn<'a> {
    pub(crate) snapshot: &'a A11ySnapshot,
    pub(crate) ids: &'a NodeIdMap,
    pub(crate) build: &'a BuildRecord,
    pub(crate) order: &'a [NodeId],
}

impl<'a> Turn<'a> {
    pub(crate) fn new(
        snapshot: &'a A11ySnapshot,
        ids: &'a NodeIdMap,
        build: &'a BuildRecord,
        order: &'a [NodeId],
    ) -> Self {
        Self {
            snapshot,
            ids,
            build,
            order,
        }
    }

    fn focus_owner(&self) -> Option<(NodeId, NodeId)> {
        let stop = self.snapshot.focus?;
        let records = &self.build.records;
        Some((stop, records.raw(records.owner(stop)?)?))
    }

    fn valid(&self, raw: NodeId) -> Option<NodeId> {
        let live = self.ids.resolve_live(raw);
        self.order.contains(&live).then_some(live)
    }
}

#[derive(Default)]
pub(crate) struct Decision {
    target: Option<NodeId>,
    clear: bool,
    pub(crate) modal_reset: bool,
    pub(crate) traversed: bool,
}

impl Decision {
    fn clear() -> Self {
        Self {
            clear: true,
            ..Self::default()
        }
    }

    fn focus(id: NodeId) -> Self {
        Self {
            target: Some(id),
            ..Self::default()
        }
    }
}

/// Keep the winning decision until the scroll pass has established the final tree.
pub(crate) struct Resolution {
    pub(crate) decision: Decision,
    overlays: Overlays,
    active: Option<ModalInstance>,
}

impl FocusHistory {
    pub(crate) fn apply(
        &mut self,
        root: &mut dyn Widget,
        focus: &mut FocusManager,
        turn: &Turn<'_>,
        intents: Intents,
    ) -> Resolution {
        let overlays = Overlays::collect(root, turn);
        let active = overlays
            .top()
            .filter(|m| is_active_modal(turn.snapshot, m.id));
        let current = focus.current();
        let decision = if turn.snapshot.locked {
            Decision::default()
        } else if let Some(winner) = self.explicit(turn, &overlays, current, intents) {
            winner
        } else {
            self.automatic(turn, &overlays, active, current)
        };
        focus.set(decision.target, turn.order);
        self.interrupted_tab = None;
        Resolution {
            decision,
            overlays,
            active,
        }
    }

    fn automatic(
        &self,
        turn: &Turn<'_>,
        overlays: &Overlays,
        active: Option<ModalInstance>,
        current: Option<NodeId>,
    ) -> Decision {
        let mut clear = false;
        for target in self.returns(overlays, turn.ids) {
            if let Some(id) = turn.restore(target) {
                return Decision::focus(id);
            }
            clear |= target == RestoreTarget::ExplicitClear;
        }
        if let Some(id) = overlays.entry {
            return Decision {
                modal_reset: true,
                ..Decision::focus(id)
            };
        }
        if clear && overlays.top().is_none() {
            return Decision::default();
        }
        if let Some(id) = current.filter(|id| turn.order.contains(id)) {
            return Decision::focus(id);
        }
        self.continuity(turn, overlays, active, current)
    }

    fn continuity(
        &self,
        turn: &Turn<'_>,
        overlays: &Overlays,
        active: Option<ModalInstance>,
        current: Option<NodeId>,
    ) -> Decision {
        let same = self
            .prev_modal
            .zip(active)
            .is_some_and(|(a, b)| same_modal_instance(a, b, turn.ids));
        if same && self.explicit_clear {
            return Decision::clear();
        }
        if turn.order.is_empty() || active.is_none_or(|m| m.gen == 0) {
            return Decision::default();
        }
        let heading = overlays.heading;
        if same {
            return self
                .survivor(turn, current, heading)
                .map_or_else(Decision::default, Decision::focus);
        }
        // A quiet dialog has exactly one destination when its cover leaves.
        if turn.order.len() == 1 && heading == turn.order.first().copied() {
            return Decision::focus(turn.order[0]);
        }
        Decision::default()
    }

    fn survivor(
        &self,
        turn: &Turn<'_>,
        current: Option<NodeId>,
        heading: Option<NodeId>,
    ) -> Option<NodeId> {
        let previous = current.filter(|id| Some(*id) != heading)?;
        let pos = self.prev_order.iter().position(|&id| id == previous)?;
        self.prev_order[pos + 1..]
            .iter()
            .filter_map(|&id| turn.valid(id))
            .find(|&id| Some(id) != heading)
    }

    pub(crate) fn commit(
        &mut self,
        root: &mut dyn Widget,
        turn: &Turn<'_>,
        mut result: Resolution,
        rebuilt: bool,
    ) -> bool {
        if rebuilt {
            result.overlays = Overlays::collect(root, turn);
        }
        let top = result.overlays.top();
        let active = top.filter(|m| is_active_modal(turn.snapshot, m.id));
        let consumed = active.filter(|&m| result.consumed(m, turn));
        let overlays = result.overlays;
        overlays.commit(root, turn, consumed, self);
        let modal_changed = match (self.prev_modal, active) {
            (Some(old), Some(new)) => !same_modal_instance(old, new, turn.ids),
            (old, new) => old != new,
        };
        self.prev_modal = active;
        self.prev_focus = turn.focus_owner();
        self.explicit_clear = consumed.is_some() && result.decision.clear;
        if !turn.snapshot.locked {
            self.prev_modals = overlays.stack;
            self.prev_order.clear();
            self.prev_order.extend_from_slice(turn.order);
        }
        modal_changed
    }
}

impl Resolution {
    fn consumed(&self, m: ModalInstance, turn: &Turn<'_>) -> bool {
        self.active
            .is_some_and(|a| same_modal_instance(a, m, turn.ids))
            && (self.decision.clear || turn.snapshot.focus.is_some())
    }
}
