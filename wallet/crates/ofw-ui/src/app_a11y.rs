//! This module normalizes accessibility snapshots, enforces modal isolation and checks action
//! eligibility for [`crate::App`].

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, NodeId, NodeIdMap, Role, States,
};
use crate::access_builder::FinishedBuild;
use crate::access_relations::{ancestors, eligible_active, is_descendant_or_owned, owned_subtree};
use crate::app_secure::{seal_secure_fields, secure_widgets};
use crate::focus::modal_scope;
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;

/// `build_raw_snapshot` builds the next snapshot without focus. It also returns the ids that tie
/// a widget to a secure field or to a node the seal removed. They come from the builder's record
/// of who published each node and from the focus stops each widget declares.
pub(crate) fn build_raw_snapshot(
    root: &dyn Widget,
    id_map: &mut NodeIdMap,
    title: &str,
    size: Size,
    revision: u64,
) -> (A11ySnapshot, BTreeSet<NodeId>) {
    let mut builder = A11yBuilder::new(id_map, root.id());
    let _ = root.build_a11y(&mut builder);
    let FinishedBuild {
        mut nodes,
        publications,
        mut contested,
    } = builder.finish();
    let root_id = ensure_window_root(&mut nodes, id_map, title, size);
    // The root stays, so the snapshot keeps a tree. Every other node in its contest still leaves.
    contested.remove(&root_id);
    let secure_nodes = normalize_snapshot_nodes(&mut nodes, &contested);
    let snapshot = A11ySnapshot {
        revision,
        root: root_id,
        nodes,
        focus: None,
        active_descendant: None,
        events: Vec::new(),
    };
    (
        snapshot,
        secure_widgets(root, &publications, id_map, &secure_nodes),
    )
}

fn normalize_snapshot_nodes(
    nodes: &mut Vec<A11yNode>,
    contested: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    prune_relations(nodes);
    let secure_nodes = seal_secure_fields(nodes, contested);
    expose_focus_actions(nodes);
    apply_modal_isolation(nodes);
    strip_blocked_actions(nodes);
    secure_nodes
}

fn ensure_window_root(
    nodes: &mut Vec<A11yNode>,
    id_map: &mut NodeIdMap,
    title: &str,
    size: Size,
) -> NodeId {
    let top: Vec<NodeId> = nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .map(|n| n.id)
        .collect();
    if let Some(id) = single_window_root(nodes, &top) {
        return id;
    }
    let used: BTreeSet<NodeId> = nodes.iter().map(|node| node.id).collect();
    let win_id = id_map.window_root_id(&used);
    let bounds = Rect::from_origin_size(Point::ZERO, size);
    let mut window = A11yNode::new(win_id, Role::Window, title, bounds);
    window.children = top;
    for node in nodes.iter_mut().filter(|node| node.parent.is_none()) {
        node.parent = Some(win_id);
    }
    nodes.insert(0, window);
    win_id
}

fn single_window_root(nodes: &[A11yNode], top: &[NodeId]) -> Option<NodeId> {
    let [only] = top else { return None };
    nodes
        .iter()
        .any(|n| n.id == *only && n.role == Role::Window)
        .then_some(*only)
}

/// `prune_relations` drops relation targets a bridge couldn't resolve. These are targets missing
/// from the tree, a node's own ancestors in `owns`, and an active descendant outside its
/// container. The published tree then passes its own validator, and each node's active
/// descendant agrees with the snapshot's.
fn prune_relations(nodes: &mut [A11yNode]) {
    let present: BTreeSet<NodeId> = nodes.iter().map(|n| n.id).collect();
    for node in nodes.iter_mut() {
        node.relations.retain(|id| present.contains(&id));
    }
    let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let fixes: Vec<(BTreeSet<NodeId>, bool)> = nodes
        .iter()
        .map(|n| {
            let mut above = ancestors(n.id, &index);
            above.insert(n.id);
            let stray = n
                .relations
                .active_descendant
                .is_some_and(|a| !is_descendant_or_owned(n.id, a, &index));
            (above, stray)
        })
        .collect();
    for (node, (above, stray)) in nodes.iter_mut().zip(fixes) {
        node.relations.owns.retain(|id| !above.contains(id));
        if stray {
            node.relations.active_descendant = None;
        }
    }
}

fn apply_modal_isolation(nodes: &mut [A11yNode]) {
    let Some(modal_id) = nodes
        .iter()
        .rev()
        .find(|node| node.states.contains(States::MODAL))
        .map(|node| node.id)
    else {
        return;
    };
    let (inside, above) = {
        let index: BTreeMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
        (owned_subtree(&index, modal_id), ancestors(modal_id, &index))
    };
    for node in nodes.iter_mut() {
        if above.contains(&node.id) {
            node.actions.clear();
        } else if !inside.contains(&node.id) {
            node.states.insert(States::INACCESSIBLE);
        }
    }
    clear_hidden_active_descendants(nodes);
}

fn clear_hidden_active_descendants(nodes: &mut [A11yNode]) {
    let hidden: BTreeSet<NodeId> = nodes
        .iter()
        .filter(|n| n.states.contains(States::INACCESSIBLE))
        .map(|n| n.id)
        .collect();
    for node in nodes.iter_mut().filter(|n| !hidden.contains(&n.id)) {
        if node
            .relations
            .active_descendant
            .is_some_and(|a| hidden.contains(&a))
        {
            node.relations.active_descendant = None;
        }
    }
}

/// `expose_focus_actions` gives every focusable node the `focus` action, so an assistive tool can
/// focus each node the keyboard can reach. `strip_blocked_actions` then clears it again on
/// disabled and inaccessible nodes.
fn expose_focus_actions(nodes: &mut [A11yNode]) {
    for node in nodes.iter_mut() {
        if node.states.contains(States::FOCUSABLE) {
            node.actions.focus = true;
        }
    }
}

fn strip_blocked_actions(nodes: &mut [A11yNode]) {
    for node in nodes.iter_mut() {
        if node.states.contains(States::DISABLED) || node.states.contains(States::INACCESSIBLE) {
            node.actions.clear();
        }
    }
}

pub(crate) fn apply_focus_to_snapshot(snapshot: &mut A11ySnapshot, focus: Option<NodeId>) {
    for node in &mut snapshot.nodes {
        node.states.remove(States::FOCUSED);
    }
    let valid_focus = focus.filter(|&id| {
        snapshot.node(id).is_some_and(|node| {
            node.states.contains(States::FOCUSABLE)
                && !node.states.contains(States::DISABLED)
                && !node.states.contains(States::INACCESSIBLE)
        })
    });
    snapshot.focus = valid_focus;
    let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    snapshot.active_descendant = valid_focus.and_then(|focus_id| eligible_active(focus_id, &index));
    if let Some(id) = valid_focus {
        if let Some(node) = snapshot.nodes.iter_mut().find(|n| n.id == id) {
            node.states.insert(States::FOCUSED);
        }
    }
}

pub(crate) fn can_deliver_to(snapshot: &A11ySnapshot, id: NodeId) -> bool {
    let Some(node) = snapshot.node(id) else {
        return false;
    };
    if node.states.contains(States::DISABLED) || node.states.contains(States::INACCESSIBLE) {
        return false;
    }
    modal_scope(snapshot).is_none_or(|scope| scope.contains(&id))
}

pub(crate) fn check_a11y_gate(
    snapshot: &A11ySnapshot,
    id: NodeId,
    action: &A11yAction,
) -> Option<A11yResult> {
    let Some(node) = snapshot.node(id) else {
        return Some(A11yResult::Unsupported);
    };
    if node.states.contains(States::DISABLED) || node.states.contains(States::INACCESSIBLE) {
        return Some(A11yResult::Rejected);
    }
    // A modal's ancestors stay exposed for structure, but no action may run on them, including
    // the caret and selection moves a text node allows without listing them.
    if modal_scope(snapshot).is_some_and(|scope| !scope.contains(&id)) {
        return Some(A11yResult::Rejected);
    }
    // A secure field publishes no text, so read-only alone decides.
    if is_text_mutation(action) && node.states.contains(States::READ_ONLY) {
        return Some(A11yResult::Rejected);
    }
    if matches!(action, A11yAction::ScrollToRow(_)) && node.role != Role::Table {
        return Some(A11yResult::Unsupported);
    }
    if !node.actions.supports(action) && !is_text_selection(node, action) {
        return Some(A11yResult::Unsupported);
    }
    None
}

/// `is_text_selection` reports whether `action` moves the caret or the selection on a text node. A
/// secure field counts as a text node even without published text.
fn is_text_selection(node: &A11yNode, action: &A11yAction) -> bool {
    (node.text.is_some() || node.role == Role::SecureTextField)
        && matches!(
            action,
            A11yAction::SetCaret(_) | A11yAction::SetSelection(_, _)
        )
}

fn is_text_mutation(action: &A11yAction) -> bool {
    matches!(
        action,
        A11yAction::SetText
            | A11yAction::InsertText { .. }
            | A11yAction::ReplaceText { .. }
            | A11yAction::DeleteText { .. }
    )
}

pub(crate) fn resolve_a11y_focus_target(
    id: NodeId,
    result: A11yResult,
    focus_request: Option<Option<NodeId>>,
    next: &A11ySnapshot,
    order: &[NodeId],
) -> Option<Option<NodeId>> {
    if order.contains(&id) {
        return Some(Some(id));
    }
    if result != A11yResult::Handled {
        return None;
    }
    if let Some(Some(target)) = focus_request {
        if order.contains(&target) {
            return Some(Some(target));
        }
    }
    order
        .iter()
        .copied()
        .find(|&anc| {
            next.node(anc)
                .is_some_and(|n| n.relations.active_descendant == Some(id))
        })
        .map(Some)
}
