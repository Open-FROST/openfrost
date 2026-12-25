//! Match each close to a published opening and check the target in the new build.

use super::*;

impl ReturnOrigin {
    /// While a lock hides the tree, the last unlocked order still identifies
    /// the review that supplied a popup stop, even if its whole sheet changes.
    pub(crate) fn bind(
        target: RestoreTarget,
        below: Option<ModalInstance>,
        popup: Option<&FocusHistory>,
        ids: &NodeIdMap,
    ) -> Option<Self> {
        let Some(history) = popup else {
            return below.map(Self::Below);
        };
        let previous = &history.prev_modals;
        if let Some(&top) = previous.last() {
            if target.was_in(&history.prev_order, ids) {
                return Some(Self::Published(top));
            }
        }
        let lower = below?;
        let old = previous
            .iter()
            .find(|m| same_widget(m.id, lower.id, Some(ids)));
        Some(Self::Below(old.copied().unwrap_or(lower)))
    }

    fn admits(self, top: ModalInstance, ids: &NodeIdMap) -> bool {
        match self {
            Self::Published(source) => same_modal_instance(source, top, ids),
            Self::Below(lower) => !same_widget(lower.id, top.id, Some(ids)) || lower.gen == top.gen,
        }
    }
}

impl RestoreTarget {
    fn was_in(self, order: &[NodeId], ids: &NodeIdMap) -> bool {
        let stop = match self {
            Self::Node(stop) | Self::OpenerOwned { stop, .. } => stop,
            Self::ExplicitClear => return false,
        };
        order.iter().any(|&id| same_widget(id, stop, Some(ids)))
    }

    pub(crate) fn same_target(self, other: Self, ids: &NodeIdMap) -> bool {
        let same = |a, b| same_widget(a, b, Some(ids));
        match (self, other) {
            (Self::Node(a), Self::Node(b)) => same(a, b),
            (
                Self::OpenerOwned {
                    opener_widget: a,
                    stop: x,
                },
                Self::OpenerOwned {
                    opener_widget: b,
                    stop: y,
                },
            ) => same(a, b) && same(x, y),
            (Self::ExplicitClear, Self::ExplicitClear) => true,
            _ => false,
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
    /// A new top cuts off the whole old stack. A surviving top cuts off itself
    /// and everything it still covers, even when it cannot take initial focus.
    pub(super) fn returns<'a>(
        &'a self,
        overlays: &'a Overlays,
        ids: &'a NodeIdMap,
    ) -> impl Iterator<Item = RestoreTarget> + 'a {
        let top = overlays.top();
        let start = top.map_or(0, |top| {
            self.prev_modals
                .iter()
                .position(|&m| same_modal_instance(m, top, ids))
                .map_or(self.prev_modals.len(), |i| i + 1)
        });
        self.prev_modals[start..]
            .iter()
            .rev()
            .filter_map(move |&m| {
                let restore = overlays
                    .closing
                    .iter()
                    .find(|r| same_modal_instance(m, r.modal, ids))?;
                restore
                    .origin
                    .zip(top)
                    .is_none_or(|(origin, top)| origin.admits(top, ids))
                    .then_some(restore.target)
            })
    }
}
