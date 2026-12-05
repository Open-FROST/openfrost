//! This module diffs consecutive accessibility snapshots to emit semantic tree events.

use std::collections::{HashMap, HashSet};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_diff_text::diff_text;
use crate::access_id::NodeId;
use crate::access_role::A11yValue;
use crate::access_state::States;
use crate::access_tree::A11yEvent;

pub(crate) struct DiffResult {
    pub(crate) changed: bool,
    pub(crate) events: Vec<A11yEvent>,
    pub(crate) destroyed: Vec<NodeId>,
}

pub(crate) fn diff_snapshots(
    prev: &A11ySnapshot,
    next: &A11ySnapshot,
    explicit: Vec<A11yEvent>,
) -> DiffResult {
    let prev_map = node_map(prev);
    let next_map = node_map(next);
    let mut events = Vec::new();
    let destroyed = collect_destroyed(prev, &next_map, &mut events);
    collect_created(next, &prev_map, &mut events);
    for node in &next.nodes {
        if let Some(old) = prev_map.get(&node.id) {
            diff_node(old, node, &next_map, &explicit, &mut events);
        }
    }
    push_focus_event(prev.focus, next.focus, &mut events);
    events.extend(explicit);
    let changed = !events.is_empty()
        || prev.nodes != next.nodes
        || prev.focus != next.focus
        || prev.active_descendant != next.active_descendant;
    DiffResult {
        changed,
        events,
        destroyed,
    }
}

fn push_focus_event(prev: Option<NodeId>, next: Option<NodeId>, events: &mut Vec<A11yEvent>) {
    if prev != next {
        if let Some(focus_id) = next {
            events.push(A11yEvent::FocusChanged(focus_id));
        }
    }
}

fn node_map(snapshot: &A11ySnapshot) -> HashMap<NodeId, &A11yNode> {
    snapshot.nodes.iter().map(|node| (node.id, node)).collect()
}

fn collect_destroyed(
    prev: &A11ySnapshot,
    next_map: &HashMap<NodeId, &A11yNode>,
    events: &mut Vec<A11yEvent>,
) -> Vec<NodeId> {
    let mut destroyed = Vec::new();
    for node in &prev.nodes {
        if !next_map.contains_key(&node.id) {
            destroyed.push(node.id);
            events.push(A11yEvent::Destroyed(node.id));
        }
    }
    destroyed
}

fn collect_created(
    next: &A11ySnapshot,
    prev_map: &HashMap<NodeId, &A11yNode>,
    events: &mut Vec<A11yEvent>,
) {
    for node in &next.nodes {
        if !prev_map.contains_key(&node.id) {
            events.push(A11yEvent::Created(node.id));
        }
    }
}

fn diff_node(
    old: &A11yNode,
    new: &A11yNode,
    next_map: &HashMap<NodeId, &A11yNode>,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if old.name != new.name {
        events.push(A11yEvent::NameChanged(new.id));
    }
    if !values_equal(&old.value, &new.value) {
        events.push(A11yEvent::ValueChanged(new.id));
    }
    diff_states(old.id, old.states, new.states, events);
    if surviving_reordered(&old.children, &new.children, next_map) {
        events.push(A11yEvent::Reordered(new.id));
    }
    if old.relations.active_descendant != new.relations.active_descendant {
        events.push(A11yEvent::ActiveDescendantChanged {
            container: new.id,
            active: new.relations.active_descendant,
        });
    }
    if let (Some(old_text), Some(new_text)) = (&old.text, &new.text) {
        diff_text(new.id, old_text, new_text, explicit, events);
    }
}

fn diff_states(id: NodeId, old: States, new: States, events: &mut Vec<A11yEvent>) {
    if without_focus(old) != without_focus(new) {
        events.push(A11yEvent::StateChanged(id));
    }
    if old.contains(States::SELECTED) != new.contains(States::SELECTED) {
        events.push(A11yEvent::SelectionChanged(id));
    }
    if !old.contains(States::EXPANDED) && new.contains(States::EXPANDED) {
        events.push(A11yEvent::RowExpanded(id));
    }
    if old.contains(States::EXPANDED) && !new.contains(States::EXPANDED) {
        events.push(A11yEvent::RowCollapsed(id));
    }
}

fn without_focus(mut states: States) -> States {
    states.remove(States::FOCUSED);
    states
}

fn surviving_reordered(
    old_children: &[NodeId],
    new_children: &[NodeId],
    next_map: &HashMap<NodeId, &A11yNode>,
) -> bool {
    let old_set: HashSet<NodeId> = old_children.iter().copied().collect();
    let old_surviving: Vec<NodeId> = old_children
        .iter()
        .copied()
        .filter(|id| next_map.contains_key(id))
        .collect();
    let new_surviving: Vec<NodeId> = new_children
        .iter()
        .copied()
        .filter(|id| old_set.contains(id))
        .collect();
    old_surviving.len() > 1 && old_surviving != new_surviving
}

fn values_equal(a: &Option<A11yValue>, b: &Option<A11yValue>) -> bool {
    match (a, b) {
        (
            Some(A11yValue::Range {
                value: va,
                min: mna,
                max: mxa,
                step: sa,
                text: ta,
            }),
            Some(A11yValue::Range {
                value: vb,
                min: mnb,
                max: mxb,
                step: sb,
                text: tb,
            }),
        ) => {
            va.map(f64::to_bits) == vb.map(f64::to_bits)
                && mna.to_bits() == mnb.to_bits()
                && mxa.to_bits() == mxb.to_bits()
                && sa.to_bits() == sb.to_bits()
                && ta == tb
        }
        _ => a == b,
    }
}
