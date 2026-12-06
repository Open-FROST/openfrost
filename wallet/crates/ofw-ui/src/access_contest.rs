//! This module defines [`Contests`]. It records each id that more than one node of a build
//! resolved to, and finds the contests the seal must remove.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, Role};
use crate::access_id::NodeId;
use crate::access_relations::owned_subtree;
use crate::access_shell::{published_root, shell_ids};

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

    /// `secure_ids` returns the final ids of every node in a secure contest. `nodes` must carry
    /// their final ids, roles and relations, with each relation resolved to a live id.
    ///
    /// The seal names nodes by id, so it can't tell the nodes in a contest apart. A contest is
    /// therefore secure when the seal reaches any of its nodes. The seal reaches each secure field,
    /// each node below a node it reaches or owned by one, and each id such a node owns. It also
    /// reaches each node of a secure contest, so one contest can make the next one secure. The
    /// reach never starts from a shell, so the contest of the root or of a modal node reaches
    /// nothing below it.
    pub(crate) fn secure_ids(&self, nodes: &[A11yNode]) -> BTreeSet<NodeId> {
        let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
        let shells = shell_ids(nodes, published_root(nodes));
        let fields = nodes.iter().filter(|n| n.role == Role::SecureTextField);
        let mut roots: Vec<NodeId> = fields.map(|n| n.id).collect();
        let mut pending = self.final_ids(nodes);
        let (mut reached, mut secure) = (BTreeSet::new(), BTreeSet::new());
        loop {
            for root in roots.drain(..) {
                reach(&index, root, &mut reached);
            }
            let touched = |ids: &Vec<NodeId>| ids.iter().any(|id| reached.contains(id));
            let (hit, rest): (Vec<_>, Vec<_>) = pending.into_iter().partition(touched);
            if hit.is_empty() {
                return secure;
            }
            let ids = hit.into_iter().flatten();
            secure.extend(ids.clone());
            roots = ids.filter(|id| !shells.contains(id)).collect();
            pending = rest;
        }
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

    /// `final_ids` lists the final ids of the nodes in each contest.
    fn final_ids(&self, nodes: &[A11yNode]) -> Vec<Vec<NodeId>> {
        let id_at = |&index: &usize| nodes.get(index).map(|node| node.id);
        let ids = |indexes: &Vec<usize>| indexes.iter().filter_map(id_at).collect();
        self.by_id.values().map(ids).collect()
    }
}

/// `reach` adds to `reached` what the seal reaches from `root`: the nodes below it and owned by
/// it, and every id that one of those nodes owns, even one of its own ancestors.
fn reach(index: &BTreeMap<NodeId, &A11yNode>, root: NodeId, reached: &mut BTreeSet<NodeId>) {
    for id in owned_subtree(index, root) {
        reached.insert(id);
        if let Some(node) = index.get(&id) {
            reached.extend(node.relations.owns.iter().copied());
        }
    }
}
