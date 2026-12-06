//! This module names the nodes the seal keeps as a hollow shell instead of removing them. The
//! snapshot needs its root, and a modal node keeps the background out of reach.

use std::collections::BTreeSet;

use crate::access::{A11yNode, Role};
use crate::access_id::NodeId;
use crate::access_state::States;

/// `SHELL_NAME` names every shell. A window or dialog must have a name, and the name a widget gave
/// it could carry what the user typed.
const SHELL_NAME: &str = "Unavailable";

/// `published_root` returns the root a build publishes itself: its only top-level node, when that
/// node is a window.
pub(crate) fn published_root(nodes: &[A11yNode]) -> Option<NodeId> {
    let mut top = nodes.iter().filter(|n| n.parent.is_none());
    match (top.next(), top.next()) {
        (Some(only), None) if only.role == Role::Window => Some(only.id),
        _ => None,
    }
}

/// `shell_ids` lists the nodes the seal keeps as a shell: `root` and every modal node.
pub(crate) fn shell_ids(nodes: &[A11yNode], root: Option<NodeId>) -> BTreeSet<NodeId> {
    let modal = nodes.iter().filter(|n| n.states.contains(States::MODAL));
    modal.map(|n| n.id).chain(root).collect()
}

/// `hollow` empties a shell. It keeps the id, role, parent, children, relations and modal state.
/// It replaces the name with `SHELL_NAME`, and clears the value, text, description and every
/// action. The shell can't take focus and can't be edited.
pub(crate) fn hollow(node: &mut A11yNode) {
    node.name = SHELL_NAME.into();
    node.value = None;
    node.text = None;
    node.description = None;
    node.states.remove(States::FOCUSABLE);
    node.states.remove(States::EDITABLE);
    node.actions.clear();
}
