//! This module plans the seal of a build. One walk from every secure field finds each node the
//! seal hides. It also tells when the seal would take a node the snapshot can't lose.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, Role};
use crate::access_id::NodeId;
use crate::access_relations::ancestors;
use crate::access_state::States;

/// `seal_plan` returns the ids of the nodes the seal hides. `nodes` must carry their final ids,
/// roles and relations, with each relation resolved to a live id.
///
/// The seal hides the nodes below each secure field and the nodes it owns, and the nodes below
/// and owned by those in turn. A walk never enters an ancestor of its start, and never follows
/// an `owns` entry that names the owner's own ancestor.
///
/// The walks share one visited set, so each node is walked once. A walk that runs back into its
/// own start or above it is an ownership cycle. The plan then walks again from each field alone,
/// which keeps the result exact.
pub(crate) fn seal_plan(nodes: &[A11yNode]) -> BTreeSet<NodeId> {
    let fields: Vec<NodeId> = nodes
        .iter()
        .filter(|n| n.role == Role::SecureTextField)
        .map(|n| n.id)
        .collect();
    if fields.is_empty() {
        return BTreeSet::new();
    }
    let index = seal_index(nodes);
    let mut reach = Reach::new(&index, true);
    reach.walk_all(&fields);
    if reach.looped {
        reach = Reach::new(&index, false);
        reach.walk_all(&fields);
    }
    reach.hidden
}

/// `seal_takes_a_keeper` reports whether `sealed` holds the root a build publishes itself or a
/// modal node. The snapshot can't lose either, so such a build locks the window.
pub(crate) fn seal_takes_a_keeper(nodes: &[A11yNode], sealed: &BTreeSet<NodeId>) -> bool {
    let root = published_root(nodes);
    let keeper = |n: &&A11yNode| n.states.contains(States::MODAL) || Some(n.id) == root;
    nodes.iter().filter(keeper).any(|n| sealed.contains(&n.id))
}

/// `published_root` returns the root a build publishes itself: its only top-level node, when that
/// node is a window.
pub(crate) fn published_root(nodes: &[A11yNode]) -> Option<NodeId> {
    let mut top = nodes.iter().filter(|n| n.parent.is_none());
    match (top.next(), top.next()) {
        (Some(only), None) if only.role == Role::Window => Some(only.id),
        _ => None,
    }
}

/// `seal_index` indexes `nodes` by id for the seal.
fn seal_index(nodes: &[A11yNode]) -> BTreeMap<NodeId, &A11yNode> {
    #[cfg(test)]
    tests::count_index();
    nodes.iter().map(|n| (n.id, n)).collect()
}

/// `Reach` records what the walks of one plan found.
struct Reach<'i, 'n> {
    index: &'i BTreeMap<NodeId, &'n A11yNode>,
    /// This flag makes every walk share `reached` as its visited set.
    shared: bool,
    /// These are the nodes some walk visited, its start included.
    reached: BTreeSet<NodeId>,
    /// These are the nodes the seal hides.
    hidden: BTreeSet<NodeId>,
    /// This flag tells that a walk ran back into its own start or above it.
    looped: bool,
}

impl<'i, 'n> Reach<'i, 'n> {
    fn new(index: &'i BTreeMap<NodeId, &'n A11yNode>, shared: bool) -> Reach<'i, 'n> {
        Reach {
            index,
            shared,
            reached: BTreeSet::new(),
            hidden: BTreeSet::new(),
            looped: false,
        }
    }

    /// `walk_all` walks from each of `fields`.
    fn walk_all(&mut self, fields: &[NodeId]) {
        for &field in fields {
            self.walk(field);
        }
    }

    /// `walk` hides what the seal reaches from `start`. A walk that runs back into `start`
    /// doesn't hide it, since a field never hides itself. A walk skips an owned id that isn't in
    /// the tree and goes on with the rest.
    fn walk(&mut self, start: NodeId) {
        let mut own = BTreeSet::new();
        let seen = if self.shared {
            &mut self.reached
        } else {
            &mut own
        };
        if !seen.insert(start) {
            return;
        }
        let above = ancestors(start, self.index);
        // The stack holds only nodes in the tree, so a missing id never ends the walk.
        let mut stack: Vec<&A11yNode> = self.index.get(&start).copied().into_iter().collect();
        while let Some(node) = stack.pop() {
            for next in steps(self.index, node) {
                if next == start || above.contains(&next) {
                    self.looped = true;
                    continue;
                }
                self.hidden.insert(next);
                if seen.insert(next) {
                    stack.extend(self.index.get(&next).copied());
                }
            }
        }
        self.reached.extend(own);
    }
}

/// `steps` lists the nodes a walk reaches from `node` in one step: its children, and each node it
/// owns that isn't the node itself or one of its ancestors.
fn steps(index: &BTreeMap<NodeId, &A11yNode>, node: &A11yNode) -> Vec<NodeId> {
    let mut next = node.children.clone();
    if !node.relations.owns.is_empty() {
        let above = ancestors(node.id, index);
        let owns = node.relations.owns.iter().copied();
        next.extend(owns.filter(|id| *id != node.id && !above.contains(id)));
    }
    next
}

#[cfg(test)]
#[path = "access_reach_tests.rs"]
mod tests;
