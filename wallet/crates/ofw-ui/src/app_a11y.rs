//! This module normalizes accessibility snapshots, enforces modal isolation and checks action
//! eligibility for [`crate::App`].

use std::collections::{HashMap, HashSet};

use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11ySnapshot, NodeId, NodeIdMap,
    Role, States,
};
use crate::access_relations::{
    ancestors, descendants, eligible_active, is_descendant_or_owned, modal_subtree,
};
use crate::focus::modal_scope;
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;

pub(crate) fn build_raw_snapshot(
    root: &dyn Widget,
    id_map: &mut NodeIdMap,
    title: &str,
    size: Size,
    revision: u64,
) -> A11ySnapshot {
    let mut builder = A11yBuilder::new(id_map);
    let _ = root.build_a11y(&mut builder);
    let mut nodes = builder.finish();
    for node in &mut nodes {
        node.relations.remap(|id| id_map.resolve_live(id));
    }
    let root_id = ensure_window_root(&mut nodes, id_map, title, size);
    // Pruning comes after sealing, so no relation names a node below a secure field.
    seal_secure_fields(&mut nodes);
    prune_relations(&mut nodes);
    // Focus actions go on before isolation, so a modal's ancestors lose them with the rest.
    expose_focus_actions(&mut nodes);
    apply_modal_isolation(&mut nodes);
    strip_blocked_actions(&mut nodes);
    A11ySnapshot {
        revision,
        root: root_id,
        nodes,
        focus: None,
        active_descendant: None,
        events: Vec::new(),
    }
}

fn ensure_window_root(
    nodes: &mut Vec<A11yNode>,
    id_map: &mut NodeIdMap,
    title: &str,
    size: Size,
) -> NodeId {
    let top_level: Vec<NodeId> = nodes
        .iter()
        .filter(|node| node.parent.is_none())
        .map(|node| node.id)
        .collect();
    if top_level.len() == 1
        && nodes
            .iter()
            .find(|n| n.id == top_level[0])
            .is_some_and(|n| n.role == Role::Window)
    {
        return top_level[0];
    }
    let used: HashSet<NodeId> = nodes.iter().map(|node| node.id).collect();
    let win_id = id_map.window_root_id(&used);
    let mut window = A11yNode::new(
        win_id,
        Role::Window,
        title,
        Rect::from_origin_size(Point::ZERO, size),
    );
    window.children = top_level;
    for node in nodes.iter_mut().filter(|node| node.parent.is_none()) {
        node.parent = Some(win_id);
    }
    nodes.insert(0, window);
    win_id
}

/// `prune_relations` drops relation targets a bridge couldn't resolve. These are targets missing
/// from the tree, a node's own ancestors in `owns`, and an active descendant outside its
/// container. The published tree then passes its own validator, and each node's active
/// descendant agrees with the snapshot's.
fn prune_relations(nodes: &mut [A11yNode]) {
    let present: HashSet<NodeId> = nodes.iter().map(|n| n.id).collect();
    for node in nodes.iter_mut() {
        node.relations.retain(|id| present.contains(&id));
    }
    let index: HashMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let fixes: Vec<(HashSet<NodeId>, bool)> = nodes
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
        let index: HashMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
        (modal_subtree(&index, modal_id), ancestors(modal_id, &index))
    };
    for node in nodes.iter_mut() {
        if above.contains(&node.id) {
            // An ancestor stays exposed to hold the tree together, but an outer dialog's Cancel
            // must not run while an inner modal is open.
            node.actions.clear();
        } else if !inside.contains(&node.id) {
            node.states.insert(States::INACCESSIBLE);
        }
    }
    let hidden: HashSet<NodeId> = nodes
        .iter()
        .filter(|n| n.states.contains(States::INACCESSIBLE))
        .map(|n| n.id)
        .collect();
    // An exposed ancestor must not point a bridge at a node the modal hides.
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

/// `seal_secure_fields` publishes every secure text field as a leaf without value or text. A
/// widget could put the typed text into a child's name or text, so every node below the field
/// leaves the tree. No snapshot or derived event can then carry what the user typed.
fn seal_secure_fields(nodes: &mut Vec<A11yNode>) {
    let sealed: HashSet<NodeId> = {
        let index: HashMap<NodeId, &A11yNode> = nodes.iter().map(|n| (n.id, n)).collect();
        let fields = nodes.iter().filter(|n| n.role == Role::SecureTextField);
        fields.flat_map(|n| descendants(n.id, &index)).collect()
    };
    nodes.retain(|n| !sealed.contains(&n.id));
    for node in nodes.iter_mut().filter(|n| n.role == Role::SecureTextField) {
        node.value = None;
        node.text = None;
        node.children.clear();
    }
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
    let index: HashMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    snapshot.active_descendant = valid_focus.and_then(|focus_id| eligible_active(focus_id, &index));
    if let Some(id) = valid_focus {
        if let Some(node) = snapshot.nodes.iter_mut().find(|n| n.id == id) {
            node.states.insert(States::FOCUSED);
        }
    }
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
