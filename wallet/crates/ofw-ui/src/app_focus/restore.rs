//! Match each close to a published opening and check the target in the new build.

use super::*;

impl RestoreTarget {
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
                if let Some((below, top)) = restore.below.zip(top) {
                    if same_widget(below.id, top.id, Some(ids)) && below.gen != top.gen {
                        return None;
                    }
                }
                Some(restore.target)
            })
    }
}
