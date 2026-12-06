//! This module keeps what the user types into a secure field out of every snapshot and pending
//! event that [`crate::App`] publishes.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yEvent, A11yNode, A11ySnapshot, NodeId, Role};
use crate::access_relations::owned_subtree;

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into another node's name or text, so the nodes below the field
/// and the nodes it owns leave the tree with every link to them. The field keeps its other
/// relations, such as a visible label.
pub(crate) fn seal_secure_fields(nodes: &mut Vec<A11yNode>) {
    let sealed = sealed_nodes(nodes);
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
}

/// `sealed_nodes` lists the nodes the secure fields hide. These are the nodes below each field,
/// the nodes it owns, and the nodes below and owned by those in turn.
fn sealed_nodes(nodes: &[A11yNode]) -> BTreeSet<NodeId> {
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut sealed = BTreeSet::new();
    for field in nodes.iter().filter(|n| n.role == Role::SecureTextField) {
        let mut hidden = owned_subtree(&index, field.id);
        hidden.remove(&field.id);
        sealed.extend(hidden);
    }
    sealed
}

/// `scrub_text_events` keeps a pending text or composition event only while its node is published
/// as a plain text node. A field that turned secure, or left the tree and may return as a secure
/// field under an alias, loses the text its events carried. Caret and selection events carry
/// only offsets and stay.
pub(crate) fn scrub_text_events(events: &mut Vec<A11yEvent>, next: &A11ySnapshot) {
    let plain = |id: NodeId| {
        next.node(id)
            .is_some_and(|n| n.role != Role::SecureTextField)
    };
    events.retain(|ev| match ev {
        A11yEvent::TextChanged { id, .. }
        | A11yEvent::CompositionUpdated { id, .. }
        | A11yEvent::CompositionCommitted { id, .. } => plain(*id),
        _ => true,
    });
}
