//! This module diffs consecutive accessibility snapshots to emit semantic tree events.

use std::collections::{BTreeMap, BTreeSet};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_diff_equal::{snapshot_changed, values_equal};
use crate::access_diff_text::diff_text;
use crate::access_id::NodeId;
use crate::access_role::Role;
use crate::access_state::States;
use crate::access_tree::A11yEvent;

pub(crate) struct DiffResult {
    pub(crate) changed: bool,
    pub(crate) events: Vec<A11yEvent>,
    pub(crate) destroyed: Vec<NodeId>,
}

/// `diff_snapshots` derives the events between two snapshots. `ime_commit` is true only while an
/// input method commits, because a cleared marked range alone can't tell a commit from a cancel.
/// A lock that starts or ends is a change, even when the tree looks the same.
pub(crate) fn diff_snapshots(
    prev: &A11ySnapshot,
    next: &A11ySnapshot,
    explicit: Vec<A11yEvent>,
    ime_commit: bool,
) -> DiffResult {
    let prev_map = node_map(prev);
    let next_map = node_map(next);
    let mut events = Vec::new();
    let destroyed = collect_destroyed(prev, &next_map, &explicit, &mut events);
    collect_created(next, &prev_map, &explicit, &mut events);
    let maps = (&prev_map, &next_map);
    for node in &next.nodes {
        if let Some(old) = prev_map.get(&node.id) {
            diff_node(old, node, maps, &explicit, ime_commit, &mut events);
        }
    }
    push_focus_event(prev, next, &next_map, &explicit, &mut events);
    push_active_descendant_event(prev, next, &explicit, &mut events);
    events.extend(explicit);
    let changed = !events.is_empty() || snapshot_changed(prev, next);
    DiffResult {
        changed,
        events,
        destroyed,
    }
}

fn push_unique(events: &mut Vec<A11yEvent>, explicit: &[A11yEvent], event: A11yEvent) {
    if !explicit.contains(&event) && !events.contains(&event) {
        events.push(event);
    }
}

fn push_focus_event(
    prev: &A11ySnapshot,
    next: &A11ySnapshot,
    next_map: &BTreeMap<NodeId, &A11yNode>,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if prev.focus == next.focus {
        return;
    }
    // The node that lost focus lost its focused state, which an AT-SPI bridge reports on it.
    if let Some(old_id) = prev.focus.filter(|id| next_map.contains_key(id)) {
        push_unique(events, explicit, A11yEvent::StateChanged(old_id));
    }
    let gained = next.focus.unwrap_or(next.root);
    push_unique(events, explicit, A11yEvent::FocusChanged(gained));
}

/// `push_active_descendant_event` reports a new active descendant of the focused container. It
/// also reports a cleared one while its container survives and keeps focus, or focus clears.
fn push_active_descendant_event(
    prev: &A11ySnapshot,
    next: &A11ySnapshot,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    let prev_pair = prev.focus.zip(prev.active_descendant);
    let next_pair = next.focus.zip(next.active_descendant);
    if prev_pair == next_pair {
        return;
    }
    let change = match (next_pair, prev_pair) {
        (Some((container, active)), _) => Some((container, Some(active))),
        (None, Some((old, _))) if keeps_container(next, old) => Some((old, None)),
        _ => None,
    };
    if let Some((container, active)) = change {
        let event = A11yEvent::ActiveDescendantChanged { container, active };
        push_unique(events, explicit, event);
    }
}

/// `keeps_container` reports whether `container` survives in `next` and still holds focus, or
/// focus cleared.
fn keeps_container(next: &A11ySnapshot, container: NodeId) -> bool {
    let survives = next.node(container).is_some();
    survives && (next.focus == Some(container) || next.focus.is_none())
}

fn node_map(snapshot: &A11ySnapshot) -> BTreeMap<NodeId, &A11yNode> {
    snapshot.nodes.iter().map(|node| (node.id, node)).collect()
}

fn collect_destroyed(
    prev: &A11ySnapshot,
    next_map: &BTreeMap<NodeId, &A11yNode>,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) -> Vec<NodeId> {
    let mut destroyed = Vec::new();
    for node in &prev.nodes {
        if !next_map.contains_key(&node.id) {
            destroyed.push(node.id);
            push_unique(events, explicit, A11yEvent::Destroyed(node.id));
        }
    }
    destroyed
}

fn collect_created(
    next: &A11ySnapshot,
    prev_map: &BTreeMap<NodeId, &A11yNode>,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    for node in &next.nodes {
        if !prev_map.contains_key(&node.id) {
            push_unique(events, explicit, A11yEvent::Created(node.id));
        }
    }
}

type NodeMaps<'a, 'n> = (
    &'a BTreeMap<NodeId, &'n A11yNode>,
    &'a BTreeMap<NodeId, &'n A11yNode>,
);

fn diff_node(
    old: &A11yNode,
    new: &A11yNode,
    (prev_map, next_map): NodeMaps,
    explicit: &[A11yEvent],
    ime_commit: bool,
    events: &mut Vec<A11yEvent>,
) {
    if old.name != new.name {
        push_unique(events, explicit, A11yEvent::NameChanged(new.id));
    }
    if !values_equal(&old.value, &new.value) {
        push_unique(events, explicit, A11yEvent::ValueChanged(new.id));
    }
    diff_states(old.id, new.role, old.states, new.states, explicit, events);
    // A virtual table can grow without a visible row changing, so its logical size counts as
    // structure too.
    if surviving_reordered(&old.children, &new.children, prev_map, next_map)
        || table_size(old) != table_size(new)
    {
        push_unique(events, explicit, A11yEvent::Reordered(new.id));
    }
    if let (Some(old_text), Some(new_text)) = (&old.text, &new.text) {
        diff_text(new.id, (old_text, new_text), explicit, ime_commit, events);
    }
}

fn diff_states(
    id: NodeId,
    role: Role,
    old: States,
    new: States,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if without_focus(old) != without_focus(new) {
        push_unique(events, explicit, A11yEvent::StateChanged(id));
    }
    if old.contains(States::SELECTED) != new.contains(States::SELECTED) {
        push_unique(events, explicit, A11yEvent::SelectionChanged(id));
    }
    if role == Role::Row {
        if !old.contains(States::EXPANDED) && new.contains(States::EXPANDED) {
            push_unique(events, explicit, A11yEvent::RowExpanded(id));
        }
        if old.contains(States::EXPANDED) && !new.contains(States::EXPANDED) {
            push_unique(events, explicit, A11yEvent::RowCollapsed(id));
        }
    }
}

fn table_size(node: &A11yNode) -> Option<(usize, usize)> {
    node.table_info.map(|t| (t.rows, t.cols))
}

fn without_focus(mut states: States) -> States {
    states.remove(States::FOCUSED);
    states
}

fn surviving_reordered(
    old_children: &[NodeId],
    new_children: &[NodeId],
    prev_map: &BTreeMap<NodeId, &A11yNode>,
    next_map: &BTreeMap<NodeId, &A11yNode>,
) -> bool {
    let old_set: BTreeSet<NodeId> = old_children.iter().copied().collect();
    let new_set: BTreeSet<NodeId> = new_children.iter().copied().collect();
    let moved_out = old_children
        .iter()
        .any(|id| next_map.contains_key(id) && !new_set.contains(id));
    let moved_in = new_children
        .iter()
        .any(|id| prev_map.contains_key(id) && !old_set.contains(id));
    if moved_out || moved_in {
        return true;
    }
    let old_kept: Vec<NodeId> = old_children
        .iter()
        .copied()
        .filter(|id| new_set.contains(id))
        .collect();
    let new_kept: Vec<NodeId> = new_children
        .iter()
        .copied()
        .filter(|id| old_set.contains(id))
        .collect();
    old_kept != new_kept
}
