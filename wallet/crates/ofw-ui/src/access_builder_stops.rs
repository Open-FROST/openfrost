//! This module tells, in the middle of a build, whether the widgets placed since some point
//! declared a focus stop that the final focus order will hold. It applies the order's own tests,
//! so a dialog offers its heading exactly when its content offers no stop.

use super::A11yBuilder;
use crate::access::{A11yNode, NodeId, States};

impl A11yBuilder<'_> {
    /// `has_eligible_stop_since` reports whether a widget placed at or after `start` declares a
    /// stop the focus order will hold. The widget must take keys, as its first node decides, be
    /// the stop's first declarer and hold the stop's publisher, and the stop's node must be
    /// focusable, enabled and accessible.
    pub(crate) fn has_eligible_stop_since(&self, start: usize) -> bool {
        (start..self.records.len()).any(|index| {
            let stops = self
                .records
                .get(index)
                .map_or(&[][..], |rec| &rec.stops[..]);
            self.record_takes_keys(index)
                && stops.iter().any(|&raw| {
                    let live = self.id_map.resolve_live(raw);
                    self.first_declarer(live) == Some(index) && self.is_eligible_stop(live)
                })
        })
    }

    fn node_of(&self, live: NodeId) -> Option<&A11yNode> {
        self.assigned.get(&live).and_then(|&i| self.nodes.get(i))
    }

    /// `record_takes_keys` mirrors the reach test: a widget takes keys only while its first node
    /// is enabled and accessible.
    fn record_takes_keys(&self, index: usize) -> bool {
        let first = self.records.first_published(index, |id| self.node_of(id));
        first.is_none_or(is_enabled)
    }

    /// `first_declarer` mirrors `Records::seal_stops`: keys for a stop go to the first widget in
    /// build order that lists it and holds its publisher. The search starts at the tree's root, so
    /// an ancestor outside `start` that lists the stop takes it, as in the final order.
    fn first_declarer(&self, live: NodeId) -> Option<usize> {
        let publisher = self.records.publisher(live)?;
        (0..self.records.len()).find(|&index| {
            let rec = self.records.get(index);
            let lists =
                rec.is_some_and(|r| r.stops.iter().any(|&s| self.id_map.resolve_live(s) == live));
            lists && self.records.holds(index, publisher)
        })
    }

    fn is_eligible_stop(&self, live: NodeId) -> bool {
        self.node_of(live)
            .is_some_and(|node| node.states.contains(States::FOCUSABLE) && is_enabled(node))
    }
}

fn is_enabled(node: &A11yNode) -> bool {
    !node.states.contains(States::DISABLED) && !node.states.contains(States::INACCESSIBLE)
}
