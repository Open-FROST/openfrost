//! This module seals a snapshot. It keeps what the user types into a secure field out of the
//! published tree, with every node a secure contest touches.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, NodeId, Role};
use crate::access_relations::owned_subtree;
use crate::access_shell::{hollow, shell_ids};

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into another node's name or text, so the nodes below the field
/// and the nodes it owns leave the tree with every link to them. The field keeps its other
/// relations, such as a visible label. The nodes in `contested` leave the tree too, with the nodes
/// below them and the nodes they own.
///
/// The seal never removes `root` or a modal node. It keeps such a node as a hollow shell, and a
/// shell's own contest seals nothing below it or owned by it. A shell whose parent leaves, or whose
/// parent is a secure field, moves under `root`. It returns the ids of the secure fields, of the
/// shells and of the nodes it removed. A shell's id is secure, so the widget that built the root
/// turns secure when a secure contest takes the root's id. Every clipboard write in the window then
/// drops while the bug lasts, which fails closed.
pub(crate) fn seal_secure_fields(
    nodes: &mut Vec<A11yNode>,
    contested: &BTreeSet<NodeId>,
    root: NodeId,
) -> BTreeSet<NodeId> {
    let shells = shell_ids(nodes, Some(root));
    let mut secure = sealed_nodes(nodes, contested, &shells);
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

/// `sealed_nodes` lists the nodes the seal hides. These are the nodes below each secure field and
/// the nodes it owns, and the nodes below and owned by those in turn. They are also the nodes in
/// `contested`, with the nodes below them and the nodes they own. A shell in `contested` adds only
/// itself.
fn sealed_nodes(
    nodes: &[A11yNode],
    contested: &BTreeSet<NodeId>,
    shells: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut sealed = BTreeSet::new();
    for field in nodes.iter().filter(|n| n.role == Role::SecureTextField) {
        let mut hidden = owned_subtree(&index, field.id);
        hidden.remove(&field.id);
        sealed.extend(hidden);
    }
    for &id in contested {
        if shells.contains(&id) {
            sealed.insert(id);
        } else {
            sealed.extend(owned_subtree(&index, id));
        }
    }
    sealed
}
