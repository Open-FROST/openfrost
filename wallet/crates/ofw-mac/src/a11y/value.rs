//! This module normalizes exposed accessibility values and container selection targets.

#![forbid(unsafe_code)]

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, A11yValue, NodeId, Role, States};

#[path = "exposed.rs"]
mod exposed;

use crate::a11y::map;
use crate::a11y::notify_state::{PlannedPost, PostTarget};
use crate::a11y::table_item::data_row_ids;
use crate::a11y::tree::EffectiveTree;
pub(crate) use exposed::{
    extract_exposed_value, range_limits, states_set_value, value_description,
};

pub(crate) const AX_SELECTED_ROWS_CHANGED: &str = "AXSelectedRowsChanged";
pub(crate) const AX_SELECTED_CELLS_CHANGED: &str = "AXSelectedCellsChanged";
pub(crate) const AX_SELECTED_CHILDREN_CHANGED: &str = "AXSelectedChildrenChanged";
pub(crate) const AX_VALUE_CHANGED: &str = "AXValueChanged";

/// `ExposedValue` is the exact normalized value exposed by `accessibilityValue`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ExposedValue {
    Text(String),
    I64(i64),
    Int(i32),
    F64(f64),
}

/// `is_checkable_role` reports whether `role` exposes a 0/1/2 checkbox/radio value.
pub(crate) fn is_checkable_role(role: Role) -> bool {
    matches!(
        role,
        Role::CheckBox | Role::RadioButton | Role::CheckMenuItem | Role::RadioMenuItem
    )
}

/// `is_child_selected` normalizes selection state across rows, items, cells and radio controls. A
/// radio's explicit Boolean value decides, as it does the value `accessibilityValue` exposes.
pub(crate) fn is_child_selected(node: &A11yNode) -> bool {
    let radio = matches!(node.role, Role::RadioButton | Role::RadioMenuItem);
    match node.value {
        Some(A11yValue::Bool(on)) if radio => on,
        _ => {
            node.states.contains(States::SELECTED)
                || (radio && node.states.contains(States::CHECKED))
        }
    }
}

/// `is_secure_notification_name` reports whether `name` must be suppressed on `SecureTextField`.
pub(crate) fn is_secure_notification_name(name: &str) -> bool {
    matches!(
        name,
        AX_VALUE_CHANGED
            | "AXSelectedTextChanged"
            | AX_SELECTED_CHILDREN_CHANGED
            | AX_SELECTED_ROWS_CHANGED
            | AX_SELECTED_CELLS_CHANGED
    )
}

pub(crate) fn live_visible(snapshot: &A11ySnapshot, id: NodeId) -> Option<&A11yNode> {
    snapshot
        .node(id)
        .filter(|n| !n.states.contains(States::INACCESSIBLE))
}

pub(crate) fn selection_target(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    node: &A11yNode,
) -> Option<(NodeId, &'static str)> {
    use AX_SELECTED_CHILDREN_CHANGED as CHILDREN;
    let anc = |roles, name| Some((find_ancestor_role(snapshot, tree, node.id, roles)?.0, name));
    let pair = match node.role {
        Role::Table => (node.id, AX_SELECTED_ROWS_CHANGED),
        Role::List | Role::Menu | Role::Group | Role::Navigation => (node.id, CHILDREN),
        Role::Button => (tree.rail_parent(snapshot, node.id)?, CHILDREN),
        Role::Row => row_selection_target(snapshot, tree, node.id)?,
        Role::ListItem => anc(&[Role::List], CHILDREN)?,
        Role::MenuItem | Role::CheckMenuItem | Role::RadioMenuItem => anc(&[Role::Menu], CHILDREN)?,
        Role::RadioButton => anc(&[Role::Group], CHILDREN)?,
        Role::Cell | Role::RowHeader => cell_selection_target(snapshot, tree, node.id)?,
        _ => return None,
    };
    (tree.contains(pair.0) && live_visible(snapshot, pair.0).is_some()).then_some(pair)
}

fn row_selection_target(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    id: NodeId,
) -> Option<(NodeId, &'static str)> {
    match find_ancestor_role(snapshot, tree, id, &[Role::Table, Role::List])? {
        (pid, Role::Table) => {
            let rows = data_row_ids(snapshot, snapshot.node(pid)?);
            rows.contains(&id)
                .then_some((pid, AX_SELECTED_ROWS_CHANGED))
        }
        (pid, Role::List) => Some((pid, AX_SELECTED_CHILDREN_CHANGED)),
        _ => None,
    }
}

/// `cell_selection_target` names the table whose selected-cell getter can list `id`: one of its
/// data rows must hold `id` directly, as `selected_cell_ids` reads it.
fn cell_selection_target(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    id: NodeId,
) -> Option<(NodeId, &'static str)> {
    let (pid, _) = find_ancestor_role(snapshot, tree, id, &[Role::Table])?;
    let holds = |rid: &NodeId| {
        snapshot
            .node(*rid)
            .is_some_and(|r| r.children.contains(&id))
    };
    let rows = data_row_ids(snapshot, snapshot.node(pid)?);
    rows.iter()
        .any(holds)
        .then_some((pid, AX_SELECTED_CELLS_CHANGED))
}

fn find_ancestor_role(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    id: NodeId,
    roles: &[Role],
) -> Option<(NodeId, Role)> {
    let mut cur = tree.parent_of(id).flatten();
    let mut steps = 0;
    while let Some(pid) = cur {
        if steps >= snapshot.nodes.len() {
            return None;
        }
        steps += 1;
        let p = live_visible(snapshot, pid)?;
        if roles.contains(&p.role) {
            return Some((pid, p.role));
        }
        cur = tree.parent_of(pid).flatten();
    }
    None
}

pub(crate) fn is_secure_suppressed(ev: &A11yEvent, name: &str) -> bool {
    is_secure_notification_name(name)
        || matches!(
            ev,
            A11yEvent::StateChanged(_)
                | A11yEvent::ValueChanged(_)
                | A11yEvent::SelectionChanged(_)
                | A11yEvent::TextChanged { .. }
                | A11yEvent::CaretChanged { .. }
                | A11yEvent::SelectionTextChanged { .. }
                | A11yEvent::CompositionUpdated { .. }
                | A11yEvent::CompositionCommitted { .. }
        )
}

pub(crate) fn push_selection(
    id: NodeId,
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    posts: &mut Vec<PlannedPost>,
) {
    if !tree.contains(id) {
        return;
    }
    let Some(node) = live_visible(snapshot, id) else {
        return;
    };
    if node.role == Role::SecureTextField {
        return;
    }
    if let Some((target, name)) = selection_target(snapshot, tree, node) {
        push_node(target, snapshot.root, name, posts);
    }
}

pub(crate) fn push_mapped_event(
    ev: &A11yEvent,
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    posts: &mut Vec<PlannedPost>,
) {
    for (name, target_id) in map::notifications(ev) {
        if target_id != snapshot.root && !tree.contains(target_id) {
            continue;
        }
        if let Some(node) = live_visible(snapshot, target_id) {
            if node.role == Role::SecureTextField && is_secure_suppressed(ev, name) {
                continue;
            }
            push_node(node.id, snapshot.root, name, posts);
        }
    }
}

pub(crate) fn push_node(
    id: NodeId,
    root: NodeId,
    name: &'static str,
    posts: &mut Vec<PlannedPost>,
) {
    let target = if id == root {
        PostTarget::View
    } else {
        PostTarget::Node(id)
    };
    posts.push(PlannedPost::simple(target, name));
}

pub(crate) fn dedup_posts(posts: Vec<PlannedPost>) -> Vec<PlannedPost> {
    let mut seen: std::collections::BTreeMap<(PostTarget, &'static str), usize> =
        std::collections::BTreeMap::new();
    let mut out: Vec<PlannedPost> = Vec::with_capacity(posts.len());
    for post in posts {
        if let Some(&idx) = seen.get(&(post.target, post.name)) {
            for nid in post.user_info_nodes {
                if !out[idx].user_info_nodes.contains(&nid) {
                    out[idx].user_info_nodes.push(nid);
                }
            }
        } else {
            seen.insert((post.target, post.name), out.len());
            out.push(post);
        }
    }
    out
}
