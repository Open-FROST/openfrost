//! This module defines [`Contests`]. It records each id that more than one node of a build
//! resolved to.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::A11yNode;
use crate::access_id::NodeId;

/// `Contests` records each contested id of a build, with the indexes of the node that holds it
/// and of every later node that resolved to it.
#[derive(Debug, Default)]
pub(crate) struct Contests {
    by_id: BTreeMap<NodeId, Vec<usize>>,
}

impl Contests {
    /// `record` notes that the node at `later` resolved to `id`, which the node at `holder` holds.
    pub(crate) fn record(&mut self, id: NodeId, holder: usize, later: usize) {
        let nodes = self.by_id.entry(id).or_insert_with(|| vec![holder]);
        nodes.push(later);
    }

    /// `drop_owned` removes the id of every contest from each node's `owns`. A relation names a
    /// node by its id, so an owner could take in the wrong node of a contest. `nodes` must carry
    /// their final ids.
    pub(crate) fn drop_owned(&self, nodes: &mut [A11yNode]) {
        if self.by_id.is_empty() {
            return;
        }
        let ids: BTreeSet<NodeId> = self.final_ids(nodes).into_iter().flatten().collect();
        for node in nodes.iter_mut() {
            node.relations.owns.retain(|id| !ids.contains(id));
        }
    }

    /// `final_ids` lists the final ids of the nodes in each contest. It returns at once when the
    /// build recorded no contest.
    pub(crate) fn final_ids(&self, nodes: &[A11yNode]) -> Vec<Vec<NodeId>> {
        let id_at = |&index: &usize| nodes.get(index).map(|node| node.id);
        let ids = |indexes: &Vec<usize>| indexes.iter().filter_map(id_at).collect();
        self.by_id.values().map(ids).collect()
    }
}
