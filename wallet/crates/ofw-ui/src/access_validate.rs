//! This module verifies structural, relational, focus and range invariants on [`A11ySnapshot`].

use std::collections::{HashMap, HashSet};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_id::NodeId;
use crate::access_meta::{SetInfo, TableInfo};
use crate::access_role::{A11yValue, Role};
use crate::access_state::States;
use crate::access_text::TextInfo;
use crate::access_tree::A11yError;
use crate::geometry::Rect;

pub(crate) fn validate_snapshot(snapshot: &A11ySnapshot) -> Result<(), A11yError> {
    let index = index_nodes(snapshot)?;
    check_tree_links(snapshot, &index)?;
    for node in &snapshot.nodes {
        check_node_semantics(node, &index)?;
    }
    check_focus_and_active(snapshot, &index)
}

/// `is_descendant_or_owned` reports whether `target_id` sits below `container_id`, either in the
/// tree or below a node the container owns. Owning the container's own ancestor confers nothing,
/// since that would make the whole tree the container's.
pub(crate) fn is_descendant_or_owned(
    container_id: NodeId,
    target_id: NodeId,
    index: &HashMap<NodeId, &A11yNode>,
) -> bool {
    let Some(container) = index.get(&container_id) else {
        return false;
    };
    let above = ancestors(container_id, index);
    if container_id == target_id || above.contains(&target_id) {
        return false;
    }
    let mut visited = HashSet::new();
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

pub(crate) fn ancestors(id: NodeId, index: &HashMap<NodeId, &A11yNode>) -> HashSet<NodeId> {
    let mut found = HashSet::new();
    let mut cursor = index.get(&id).and_then(|node| node.parent);
    while let Some(parent) = cursor {
        if !found.insert(parent) {
            break;
        }
        cursor = index.get(&parent).and_then(|node| node.parent);
    }
    found
}

/// `eligible_active` gives the active descendant a focused `container_id` exposes: its relation
/// target, when that target exists, stays accessible and sits below the container.
pub(crate) fn eligible_active(
    container_id: NodeId,
    index: &HashMap<NodeId, &A11yNode>,
) -> Option<NodeId> {
    let active_id = index.get(&container_id)?.relations.active_descendant?;
    let active = index.get(&active_id)?;
    (!active.states.contains(States::INACCESSIBLE)
        && is_descendant_or_owned(container_id, active_id, index))
    .then_some(active_id)
}

fn index_nodes(snapshot: &A11ySnapshot) -> Result<HashMap<NodeId, &A11yNode>, A11yError> {
    let mut index = HashMap::with_capacity(snapshot.nodes.len());
    for node in &snapshot.nodes {
        if index.insert(node.id, node).is_some() {
            return Err(A11yError::new(format!(
                "duplicate node id {}",
                node.id.raw()
            )));
        }
    }
    let root = index
        .get(&snapshot.root)
        .ok_or_else(|| A11yError::new("root node is missing from snapshot"))?;
    if root.parent.is_some() {
        return Err(A11yError::new("root node must have no parent"));
    }
    Ok(index)
}

fn check_tree_links(
    snapshot: &A11ySnapshot,
    index: &HashMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    for node in &snapshot.nodes {
        check_parent_link(snapshot.root, node, index)?;
        check_child_links(node, index)?;
    }
    let mut visited = HashSet::with_capacity(snapshot.nodes.len());
    walk_acyclic(snapshot.root, index, &mut visited)?;
    if visited.len() != snapshot.nodes.len() {
        for node in &snapshot.nodes {
            if !visited.contains(&node.id) {
                walk_acyclic(node.id, index, &mut visited)?;
            }
        }
        return Err(A11yError::new("snapshot contains unreachable orphan nodes"));
    }
    Ok(())
}

fn check_parent_link(
    root: NodeId,
    node: &A11yNode,
    index: &HashMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    if node.id == root {
        return Ok(());
    }
    let parent_id = node
        .parent
        .ok_or_else(|| A11yError::new(format!("node {} lacks a parent", node.id.raw())))?;
    let parent = index
        .get(&parent_id)
        .ok_or_else(|| A11yError::new(format!("node {} has dangling parent", node.id.raw())))?;
    if !parent.children.contains(&node.id) {
        return Err(A11yError::new(format!(
            "parent {} omits child {}",
            parent_id.raw(),
            node.id.raw()
        )));
    }
    Ok(())
}

fn check_child_links(node: &A11yNode, index: &HashMap<NodeId, &A11yNode>) -> Result<(), A11yError> {
    let mut seen = HashSet::with_capacity(node.children.len());
    for &child_id in &node.children {
        if !seen.insert(child_id) {
            return Err(A11yError::new(format!(
                "duplicate child {} under {}",
                child_id.raw(),
                node.id.raw()
            )));
        }
        let child = index
            .get(&child_id)
            .ok_or_else(|| A11yError::new(format!("dangling child {}", child_id.raw())))?;
        if child.parent != Some(node.id) {
            return Err(A11yError::new(format!(
                "child {} disagrees on parent {}",
                child_id.raw(),
                node.id.raw()
            )));
        }
    }
    Ok(())
}

fn walk_acyclic(
    id: NodeId,
    index: &HashMap<NodeId, &A11yNode>,
    visited: &mut HashSet<NodeId>,
) -> Result<(), A11yError> {
    if !visited.insert(id) {
        return Err(A11yError::new(format!(
            "cycle detected at node {}",
            id.raw()
        )));
    }
    if let Some(node) = index.get(&id) {
        for &child in &node.children {
            walk_acyclic(child, index, visited)?;
        }
    }
    Ok(())
}

fn check_node_semantics(
    node: &A11yNode,
    index: &HashMap<NodeId, &A11yNode>,
) -> Result<(), A11yError> {
    check_name_and_states(node)?;
    check_geometry(node)?;
    check_value(node)?;
    check_relations(node, index)?;
    check_actions(node)?;
    if let Some(table) = node.table_info {
        check_table_info(node.id, node.role, table)?;
    }
    if let Some(set_info) = node.set_info {
        check_set_info(node.id, set_info)?;
    }
    if let Some(text) = &node.text {
        check_text_info(node.id, text)?;
    }
    Ok(())
}

fn check_name_and_states(node: &A11yNode) -> Result<(), A11yError> {
    if requires_name(node.role) && node.name.trim().is_empty() {
        return Err(A11yError::new(format!("unnamed node {}", node.id.raw())));
    }
    if node.states.contains(States::EXPANDED | States::COLLAPSED) {
        return Err(A11yError::new(format!(
            "node {} is both expanded and collapsed",
            node.id.raw()
        )));
    }
    if node.role == Role::SecureTextField && (node.value.is_some() || node.text.is_some()) {
        return Err(A11yError::new(format!(
            "secure field {} exposes its contents",
            node.id.raw()
        )));
    }
    Ok(())
}

fn requires_name(role: Role) -> bool {
    !matches!(role, Role::Text | Role::Separator | Role::Cell)
}

fn check_geometry(node: &A11yNode) -> Result<(), A11yError> {
    if !is_valid_rect(node.bounds) || node.clip.is_some_and(|clip| !is_valid_rect(clip)) {
        return Err(A11yError::new(format!(
            "non-finite or negative geometry on node {}",
            node.id.raw()
        )));
    }
    Ok(())
}

fn is_valid_rect(rect: Rect) -> bool {
    rect.origin().is_finite()
        && rect.size().is_finite()
        && rect.right().is_finite()
        && rect.bottom().is_finite()
        && rect.w >= 0.0
        && rect.h >= 0.0
}

fn check_value(node: &A11yNode) -> Result<(), A11yError> {
    let Some(A11yValue::Range {
        value,
        min,
        max,
        step,
        ..
    }) = &node.value
    else {
        return Ok(());
    };
    let bad = !min.is_finite()
        || !max.is_finite()
        || !step.is_finite()
        || min > max
        || *step < 0.0
        || value.is_some_and(|v| !v.is_finite() || v < *min || v > *max);
    if bad {
        return Err(A11yError::new(format!(
            "invalid range value on node {}",
            node.id.raw()
        )));
    }
    Ok(())
}

fn check_relations(node: &A11yNode, index: &HashMap<NodeId, &A11yNode>) -> Result<(), A11yError> {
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

fn check_actions(node: &A11yNode) -> Result<(), A11yError> {
    if node
        .actions
        .custom
        .iter()
        .any(|item| item.id.trim().is_empty() || item.name.trim().is_empty())
    {
        return Err(A11yError::new(format!(
            "unnamed custom action on node {}",
            node.id.raw()
        )));
    }
    let blocked =
        node.states.contains(States::DISABLED) || node.states.contains(States::INACCESSIBLE);
    if blocked && !node.actions.is_empty() {
        return Err(A11yError::new(format!(
            "disabled or inaccessible node {} exposes actions",
            node.id.raw()
        )));
    }
    Ok(())
}

/// `check_table_info` checks spans and coordinates. A bridge reports a cell's row and column
/// ranges, a row's index and a header's index, so each of those parts needs its coordinates.
fn check_table_info(id: NodeId, role: Role, table: TableInfo) -> Result<(), A11yError> {
    let needs_row = matches!(role, Role::Row | Role::RowHeader | Role::Cell);
    let needs_col = matches!(role, Role::ColumnHeader | Role::Cell);
    if table.row_span == 0
        || table.col_span == 0
        || (needs_row && table.row.is_none())
        || (needs_col && table.col.is_none())
    {
        return Err(A11yError::new(format!(
            "table part {} lacks a span or a coordinate",
            id.raw()
        )));
    }
    if let Some(row) = table.row {
        if row
            .checked_add(table.row_span)
            .is_none_or(|end| end > table.rows)
        {
            return Err(A11yError::new(format!("invalid table row on {}", id.raw())));
        }
    }
    if let Some(col) = table.col {
        if col
            .checked_add(table.col_span)
            .is_none_or(|end| end > table.cols)
        {
            return Err(A11yError::new(format!("invalid table col on {}", id.raw())));
        }
    }
    Ok(())
}

fn check_set_info(id: NodeId, set_info: SetInfo) -> Result<(), A11yError> {
    if set_info.size == 0 || set_info.position == 0 || set_info.position > set_info.size {
        return Err(A11yError::new(format!("invalid set info on {}", id.raw())));
    }
    Ok(())
}

fn check_text_info(id: NodeId, text: &TextInfo) -> Result<(), A11yError> {
    let len = text.scalar_len();
    let bad_offset =
        text.caret > len || text.selection.0 > text.selection.1 || text.selection.1 > len;
    let bad_marked = text.marked_range.is_some_and(|(s, e)| s > e || e > len);
    let bad_bounds = (!text.char_bounds.is_empty() && text.char_bounds.len() != len)
        || text.char_bounds.iter().any(|r| !is_valid_rect(*r));
    let bad_attrs = text
        .attributes
        .iter()
        .any(|r| r.start > r.end || r.end > len);
    if bad_offset || bad_marked || bad_bounds || bad_attrs {
        return Err(A11yError::new(format!(
            "invalid text metadata on {}",
            id.raw()
        )));
    }
    Ok(())
}

fn check_focus_and_active(
    snapshot: &A11ySnapshot,
    index: &HashMap<NodeId, &A11yNode>,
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
    index: &HashMap<NodeId, &A11yNode>,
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
