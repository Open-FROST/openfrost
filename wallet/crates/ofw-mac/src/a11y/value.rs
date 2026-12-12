//! This module normalizes exposed accessibility values and container selection targets.

#![forbid(unsafe_code)]

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, A11yValue, NodeId, Role, States};

use crate::a11y::map;
use crate::a11y::notify_state::{PlannedPost, PostTarget};
use crate::a11y::tree::EffectiveTree;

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

/// `ValueKey` compares two [`ExposedValue`]s for exact notification diffing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ValueKey {
    Text(String),
    I64(i64),
    Int(i32),
    F64Bits(u64),
}

/// `is_checkable_role` reports whether `role` exposes a 0/1/2 checkbox/radio value.
pub(crate) fn is_checkable_role(role: Role) -> bool {
    matches!(
        role,
        Role::CheckBox | Role::RadioButton | Role::CheckMenuItem | Role::RadioMenuItem
    )
}

/// `extract_exposed_value` computes the value returned by `accessibilityValue` for `node`.
pub(crate) fn extract_exposed_value(node: &A11yNode) -> Option<ExposedValue> {
    if matches!(node.role, Role::SecureTextField | Role::ColumnHeader) {
        return None;
    }
    let numeric = matches!(
        node.role,
        Role::Slider | Role::SpinButton | Role::ProgressBar
    );
    match &node.value {
        Some(A11yValue::Text(text)) => Some(ExposedValue::Text(text.clone())),
        Some(A11yValue::Int { value, .. }) if numeric => value.map(ExposedValue::I64),
        Some(A11yValue::Int { text, .. }) => Some(ExposedValue::Text(text.clone())),
        Some(A11yValue::Bool(checked)) => Some(check_state_value(node.states, *checked)),
        Some(A11yValue::Range { value, .. }) => {
            value.filter(|v| v.is_finite()).map(ExposedValue::F64)
        }
        None if is_checkable_role(node.role) => {
            let checked = node.states.contains(States::CHECKED)
                || (node.role == Role::RadioButton && node.states.contains(States::SELECTED));
            Some(check_state_value(node.states, checked))
        }
        None => node
            .text
            .as_ref()
            .map(|t| ExposedValue::Text(t.value.clone())),
    }
}

fn check_state_value(states: States, checked: bool) -> ExposedValue {
    if states.contains(States::MIXED) {
        ExposedValue::Int(2)
    } else if checked {
        ExposedValue::Int(1)
    } else {
        ExposedValue::Int(0)
    }
}

pub(crate) fn value_key(node: &A11yNode) -> Option<ValueKey> {
    match extract_exposed_value(node)? {
        ExposedValue::Text(s) => Some(ValueKey::Text(s)),
        ExposedValue::I64(n) => Some(ValueKey::I64(n)),
        ExposedValue::Int(n) => Some(ValueKey::Int(n)),
        ExposedValue::F64(f) => Some(ValueKey::F64Bits(f.to_bits())),
    }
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
    let pair = match node.role {
        Role::Table => (node.id, AX_SELECTED_ROWS_CHANGED),
        Role::Row => {
            match find_ancestor_role(snapshot, tree, node.id, &[Role::Table, Role::List]) {
                Some((pid, Role::Table)) => (pid, AX_SELECTED_ROWS_CHANGED),
                Some((pid, Role::List)) => (pid, AX_SELECTED_CHILDREN_CHANGED),
                _ => (node.id, AX_SELECTED_ROWS_CHANGED),
            }
        }
        Role::ListItem => (
            find_ancestor_role(snapshot, tree, node.id, &[Role::List])?.0,
            AX_SELECTED_CHILDREN_CHANGED,
        ),
        Role::Cell => (
            find_ancestor_role(snapshot, tree, node.id, &[Role::Table])?.0,
            AX_SELECTED_CELLS_CHANGED,
        ),
        _ => (node.id, AX_SELECTED_CHILDREN_CHANGED),
    };
    live_visible(snapshot, pair.0).map(|_| pair)
}

fn find_ancestor_role(
    snapshot: &A11ySnapshot,
    tree: &EffectiveTree,
    id: NodeId,
    roles: &[Role],
) -> Option<(NodeId, Role)> {
    let mut cur = tree.parent_of(id);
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
        cur = tree.parent_of(pid);
    }
    None
}

pub(crate) fn is_secure_suppressed(ev: &A11yEvent, name: &str) -> bool {
    matches!(
        name,
        AX_VALUE_CHANGED
            | "AXSelectedTextChanged"
            | AX_SELECTED_CHILDREN_CHANGED
            | AX_SELECTED_ROWS_CHANGED
            | AX_SELECTED_CELLS_CHANGED
    ) || matches!(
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
    posts: &mut Vec<PlannedPost>,
) {
    for (name, target_id) in map::notifications(ev) {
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
