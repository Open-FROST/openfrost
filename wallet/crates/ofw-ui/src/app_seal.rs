//! This module seals a snapshot. It keeps what the user types into a secure field out of the
//! published tree.

use std::collections::BTreeSet;

use crate::access::{A11yNode, NodeId, Role};

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into another node's name or text, so the nodes in `sealed`
/// leave the tree with every link to them. `sealed` holds what `seal_plan` found: the nodes below
/// and owned by each field. A field keeps its other relations, such as a visible label. The seal
/// returns the ids of the secure fields and of the nodes it removed.
///
/// `sealed` never holds the snapshot root or a modal node, because a build whose seal would take
/// one locks the window instead.
pub(crate) fn seal_secure_fields(
    nodes: &mut Vec<A11yNode>,
    sealed: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    nodes.retain(|n| !sealed.contains(&n.id));
    for node in nodes.iter_mut() {
        node.children.retain(|id| !sealed.contains(id));
        node.relations.retain(|id| !sealed.contains(&id));
        if node.role == Role::SecureTextField {
            node.value = None;
            node.text = None;
            node.relations.owns.clear();
            node.relations.active_descendant = None;
        }
    }
    let fields = nodes.iter().filter(|n| n.role == Role::SecureTextField);
    sealed.iter().copied().chain(fields.map(|n| n.id)).collect()
}
