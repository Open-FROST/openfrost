//! This module checks relations, focus and the active descendant on an [`A11ySnapshot`], and
//! holds the tree walks that [`crate::App`] shares with the validator.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_id::NodeId;
use crate::access_state::States;
use crate::access_tree::A11yError;

/// `is_descendant_or_owned` reports whether `target_id` sits below `container_id`, either in the
/// tree or below a node the container owns. Owning the container's own ancestor confers nothing,
/// since that would make the whole tree the container's.
pub(crate) fn is_descendant_or_owned(
    container_id: NodeId,
    target_id: NodeId,
    index: &BTreeMap<NodeId, &A11yNode>,
) -> bool {
    let Some(container) = index.get(&container_id) else {
        return false;
    };
    let above = ancestors(container_id, index);
    if container_id == target_id || above.contains(&target_id) {
        return false;
    }
    let mut visited = BTreeSet::new();
    let mut cursor = Some(target_id);
    while let Some(id) = cursor {
        if !visited.insert(id) {
            return false;
        }
        let owned = container.relations.owns.contains(&id) && !above.contains(&id);
        if id == container_id || owned {
            return true;
        }
        cursor = index.get(&id).and_then(|node| node.parent);
    }
    false
}

pub(crate) fn ancestors(id: NodeId, index: &BTreeMap<NodeId, &A11yNode>) -> BTreeSet<NodeId> {
    let mut found = BTreeSet::new();
    let mut cursor = index.get(&id).and_then(|node| node.parent);
    while let Some(parent) = cursor {
        if !found.insert(parent) {
            break;
        }
        cursor = index.get(&parent).and_then(|node| node.parent);
    }
    found
}

/// `owned_subtree` lists the node `id`, its descendants and the nodes it owns, and then the nodes
/// below and owned by those in turn. A popup that a dialog owns therefore stays inside the dialog.
/// Owning one of the node's own ancestors confers nothing, since that would make the whole tree
/// the node's.
pub(crate) fn owned_subtree(index: &BTreeMap<NodeId, &A11yNode>, id: NodeId) -> BTreeSet<NodeId> {
    let above = ancestors(id, index);
    let mut visited = BTreeSet::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        if !above.contains(&id) && visited.insert(id) {
            if let Some(node) = index.get(&id) {
                stack.extend(node.children.iter().chain(&node.relations.owns).copied());
            }
        }
    }
    visited
}

/// `eligible_active` gives the active descendant a focused `container_id` exposes: its relation
/// target, when that target exists, stays accessible and sits below the container.
pub(crate) fn eligible_active(
    container_id: NodeId,
    index: &BTreeMap<NodeId, &A11yNode>,
) -> Option<NodeId> {
    let active_id = index.get(&container_id)?.relations.active_descendant?;
    let active = index.get(&active_id)?;
    (!active.states.contains(States::INACCESSIBLE)
        && is_descendant_or_owned(container_id, active_id, index))
    .then_some(active_id)
}

pub(crate) fn check_relations(
    node: &A11yNode,
    index: &BTreeMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    for target in node.relations.targets() {
        if !index.contains_key(&target) {
            return Err(A11yError::new(format!(
                "dangling relation target {}",
                target.raw()
            )));
        }
    }
    let above = ancestors(node.id, index);
    if let Some(&owned) = node
        .relations
        .owns
        .iter()
        .find(|&&id| id == node.id || above.contains(&id))
    {
        return Err(A11yError::new(format!(
            "node {} owns itself or its ancestor {}",
            node.id.raw(),
            owned.raw()
        )));
    }
    if let Some(active_id) = node.relations.active_descendant {
        if !is_descendant_or_owned(node.id, active_id, index) {
            return Err(A11yError::new(format!(
                "active descendant {} is outside node {}",
                active_id.raw(),
                node.id.raw()
            )));
        }
    }
    Ok(())
}

pub(crate) fn check_focus_and_active(
    snapshot: &A11ySnapshot,
    index: &BTreeMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    check_focus(snapshot, index)?;
    let expected = snapshot.focus.and_then(|id| eligible_active(id, index));
    if snapshot.active_descendant != expected {
        return Err(A11yError::new(
            "active descendant disagrees with the focused node's relation",
        ));
    }
    Ok(())
}

fn check_focus(
    snapshot: &A11ySnapshot,
    index: &BTreeMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    let focused_nodes: Vec<NodeId> = snapshot
        .nodes
        .iter()
        .filter(|n| n.states.contains(States::FOCUSED))
        .map(|n| n.id)
        .collect();
    let Some(focus_id) = snapshot.focus else {
        return focused_nodes
            .is_empty()
            .then_some(())
            .ok_or_else(|| A11yError::new("node holds focused state without snapshot focus"));
    };
    let node = index
        .get(&focus_id)
        .ok_or_else(|| A11yError::new("focused node is missing"))?;
    if !node.states.contains(States::FOCUSABLE)
        || node.states.contains(States::INACCESSIBLE)
        || node.states.contains(States::DISABLED)
    {
        return Err(A11yError::new(
            "focused node must be focusable, enabled and accessible",
        ));
    }
    (focused_nodes == [focus_id])
        .then_some(())
        .ok_or_else(|| A11yError::new("focused state disagrees with snapshot focus"))
}
