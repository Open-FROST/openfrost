//! Match each close to a published opening and check the target in the new build.

use super::*;

impl RestoreTarget {
    const fn stop(self) -> Option<NodeId> {
        match self {
            Self::Node(stop) | Self::OpenerOwned { stop, .. } => Some(stop),
            Self::ExplicitClear => None,
        }
    }

    fn was_in(self, order: &[NodeId], ids: &NodeIdMap) -> bool {
        self.stop()
            .is_some_and(|stop| order.iter().any(|&id| same_widget(id, stop, Some(ids))))
    }

    /// Naming the stop that a popup already returns to is no new target.
    pub(crate) fn same_target(self, other: Self, ids: &NodeIdMap) -> bool {
        match (self.stop(), other.stop()) {
            (Some(a), Some(b)) => same_widget(a, b, Some(ids)),
            (a, b) => a == b,
        }
    }
}

impl Turn<'_> {
    pub(super) fn restore(&self, target: RestoreTarget) -> Option<NodeId> {
        match target {
            RestoreTarget::Node(raw) => self.valid(raw),
            RestoreTarget::OpenerOwned {
                opener_widget,
                stop,
            } => {
                let live = self.valid(stop)?;
                let records = &self.build.records;
                [records.owner(live), records.publisher(live)]
                    .into_iter()
                    .flatten()
                    .filter_map(|idx| records.raw(idx))
                    .any(|raw| same_widget(raw, opener_widget, Some(self.ids)))
                    .then_some(live)
            }
            RestoreTarget::ExplicitClear => None,
        }
    }
}

impl FocusHistory {
    /// Prefer the last unlocked opening because this update may replace a covered review.
    /// If the previous order identifies the source, only that opening can take the stop.
    pub(crate) fn return_origins(
        &self,
        target: RestoreTarget,
        below: &[ModalInstance],
        ids: &NodeIdMap,
    ) -> Option<Vec<ModalInstance>> {
        if below.is_empty() {
            return None;
        }
        let source = self
            .prev_modals
            .last()
            .filter(|_| target.was_in(&self.prev_order, ids));
        let origins = below.iter().filter_map(|m| {
            let opening = self
                .prev_modals
                .iter()
                .find(|old| same_widget(old.id, m.id, Some(ids)))
                .unwrap_or(m);
            source.is_none_or(|top| top == opening).then_some(*opening)
        });
        Some(origins.collect())
    }

    fn cutoff(&self, top: Option<ModalInstance>, ids: &NodeIdMap) -> usize {
        top.map_or(0, |top| {
            self.prev_modals
                .iter()
                .position(|&m| same_modal_instance(m, top, ids))
                .map_or(self.prev_modals.len(), |i| i + 1)
        })
    }

    /// A new top cuts off the whole old stack. A surviving top cuts off itself
    /// and everything it still covers, even when it cannot take initial focus.
    pub(super) fn returns<'a>(
        &'a self,
        overlays: &'a Overlays,
        ids: &'a NodeIdMap,
    ) -> impl Iterator<Item = RestoreTarget> + 'a {
        let top = overlays.top();
        let start = self.cutoff(top, ids);
        let published = self.prev_modals[start..]
            .iter()
            .rev()
            .filter_map(move |&m| {
                let restore = overlays
                    .closing
                    .iter()
                    .find(|r| same_modal_instance(m, r.modal, ids))?;
                top.is_none_or(|top| {
                    restore
                        .origins
                        .iter()
                        .flatten()
                        .any(|&m| same_modal_instance(m, top, ids))
                })
                .then_some(restore.target)
            });
        published.chain(self.hidden_returns(overlays, ids))
    }

    // A clipped sheet can close after leaving the stack. Its published opener
    // still qualifies on a plain screen, behind returns from the visible stack.
    fn hidden_returns<'a>(
        &'a self,
        overlays: &'a Overlays,
        ids: &'a NodeIdMap,
    ) -> impl Iterator<Item = RestoreTarget> + 'a {
        overlays.closing.iter().filter_map(move |r| {
            let listed = self
                .prev_modals
                .iter()
                .any(|&m| same_modal_instance(m, r.modal, ids));
            (overlays.top().is_none() && !listed).then_some(r.target)
        })
    }
}
