//! This module applies focus to a published snapshot and decides which actions and deliveries
//! a snapshot allows for [`crate::App`].

use std::collections::BTreeMap;

use crate::access::{A11yAction, A11yNode, A11yResult, A11ySnapshot, NodeId, Role, States};
use crate::access_relations::eligible_active;
use crate::focus::modal_scope;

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

/// `is_text_selection` reports whether `action` moves the caret or the selection on a text node
/// that takes such moves. A secure field counts as one even without published text. Static text
/// publishes its text to be read by character and by word only, so it takes neither move.
fn is_text_selection(node: &A11yNode, action: &A11yAction) -> bool {
    let takes_moves =
        node.role == Role::SecureTextField || (node.text.is_some() && node.role != Role::Text);
    takes_moves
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
