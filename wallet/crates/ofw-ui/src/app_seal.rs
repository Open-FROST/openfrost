//! This module seals a snapshot. It keeps what the user types into a secure field out of the
//! published tree, with every node a secure contest touches.

use std::collections::BTreeSet;

use crate::access::{A11yNode, NodeId, Role};
use crate::access_shell::{hollow, shell_ids};

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into another node's name or text, so the nodes in `sealed`
/// leave the tree with every link to them. `sealed` holds what `seal_plan` found: the nodes below
/// and owned by each field, and every node of a secure contest. A field keeps its other relations,
/// such as a visible label.
///
/// The seal never removes `root` or a modal node. It keeps such a node as a hollow shell. A shell
/// whose parent leaves, or whose parent is a secure field, moves under `root`. The seal returns the
/// ids of the secure fields, of the shells and of the nodes it removed.
///
/// A shell's id is secure. When a secure contest takes the id of a root a widget built, that
/// widget turns secure. Every clipboard write in the window then drops while the bug lasts, which
/// fails closed.
pub(crate) fn seal_secure_fields(
    nodes: &mut Vec<A11yNode>,
    sealed: &BTreeSet<NodeId>,
    root: NodeId,
) -> BTreeSet<NodeId> {
    let shells = shell_ids(nodes, Some(root));
    let mut secure = sealed.clone();
    let kept: BTreeSet<NodeId> = secure.intersection(&shells).copied().collect();
    let removed: BTreeSet<NodeId> = secure.difference(&kept).copied().collect();
    remove_sealed(nodes, &removed);
    keep_shells(nodes, &kept, root);
    let fields = nodes.iter().filter(|n| n.role == Role::SecureTextField);
    secure.extend(fields.map(|n| n.id));
    secure
}

/// `remove_sealed` takes the `removed` nodes out of the tree with every link to them, and empties
/// each secure field.
fn remove_sealed(nodes: &mut Vec<A11yNode>, removed: &BTreeSet<NodeId>) {
    nodes.retain(|n| !removed.contains(&n.id));
    for node in nodes.iter_mut() {
        node.children.retain(|id| !removed.contains(id));
        node.relations.retain(|id| !removed.contains(&id));
        if node.role == Role::SecureTextField {
            node.value = None;
            node.text = None;
            node.relations.owns.clear();
            node.relations.active_descendant = None;
        }
    }
}

/// `keep_shells` hollows each of `kept`. A shell whose parent left, or whose parent is a secure
/// field, moves under `root`, so every secure field stays a leaf.
fn keep_shells(nodes: &mut [A11yNode], kept: &BTreeSet<NodeId>, root: NodeId) {
    let held: BTreeSet<NodeId> = nodes
        .iter()
        .filter(|n| n.role != Role::SecureTextField)
        .map(|n| n.id)
        .collect();
    let mut moved = BTreeSet::new();
    for node in nodes.iter_mut().filter(|n| kept.contains(&n.id)) {
        hollow(node);
        if node.parent.is_some_and(|parent| !held.contains(&parent)) {
            node.parent = Some(root);
            moved.insert(node.id);
        }
    }
    for node in nodes.iter_mut() {
        node.children.retain(|id| !moved.contains(id));
        if node.id == root {
            node.children.extend(moved.iter().copied());
        }
    }
}
