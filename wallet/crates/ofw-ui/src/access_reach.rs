//! This module plans the seal of a build. One walk from every secure field and every secure
//! contest finds each node the seal hides.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, Role};
use crate::access_contest::Contests;
use crate::access_id::NodeId;
use crate::access_relations::ancestors;
use crate::access_shell::{published_root, shell_ids};

/// `seal_plan` returns the ids of the nodes the seal hides. `nodes` must carry their final ids,
/// roles and relations, with each relation resolved to a live id.
///
/// The seal hides the nodes below each secure field and the nodes it owns, and the nodes below
/// and owned by those in turn. A walk never enters an ancestor of its start, and never follows
/// an `owns` entry that names the owner's own ancestor. The seal names nodes by id, so it can't
/// tell the nodes in a contest apart. A contest is therefore secure when a walk reaches one of its
/// nodes, or names one in `owns`. Each node of a secure contest leaves with what it reaches. A
/// shell in a secure contest adds only itself, so the reach never starts from a shell.
///
/// The walks share one visited set, so each node is walked once. A walk that runs back into its
/// own start or above it is an ownership cycle. The plan then walks again from each start alone,
/// which keeps the result exact.
pub(crate) fn seal_plan(nodes: &[A11yNode], contests: &Contests) -> BTreeSet<NodeId> {
    let fields: Vec<NodeId> = nodes
        .iter()
        .filter(|n| n.role == Role::SecureTextField)
        .map(|n| n.id)
        .collect();
    if fields.is_empty() {
        return BTreeSet::new();
    }
    let index = seal_index(nodes);
    let shells = shell_ids(nodes, published_root(nodes));
    let pending = contests.final_ids(nodes);
    let mut reach = Reach::new(&index, true);
    reach.settle(&fields, pending.clone(), &shells);
    if reach.looped {
        reach = Reach::new(&index, false);
        reach.settle(&fields, pending, &shells);
    }
    reach.hidden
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
    /// These are the ids a visited node owns, its own ancestors included.
    named: BTreeSet<NodeId>,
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
            named: BTreeSet::new(),
            hidden: BTreeSet::new(),
            looped: false,
        }
    }

    /// `settle` walks from each of `fields`, then from each node of every contest a walk touches,
    /// until no walk touches another contest.
    fn settle(
        &mut self,
        fields: &[NodeId],
        mut pending: Vec<Vec<NodeId>>,
        shells: &BTreeSet<NodeId>,
    ) {
        for &field in fields {
            self.walk(field);
        }
        loop {
            let touched = |ids: &Vec<NodeId>| {
                ids.iter()
                    .any(|id| self.reached.contains(id) || self.named.contains(id))
            };
            let (hit, rest): (Vec<_>, Vec<_>) = pending.into_iter().partition(touched);
            if hit.is_empty() {
                return;
            }
            for id in hit.into_iter().flatten() {
                // Each node of a secure contest leaves, but a shell's own contest hides only it.
                self.hidden.insert(id);
                if !shells.contains(&id) {
                    self.walk(id);
                }
            }
            pending = rest;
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
            self.named.extend(node.relations.owns.iter().copied());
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
