//! This module diffs consecutive accessibility snapshots to emit semantic tree events.

use std::collections::{HashMap, HashSet};

use crate::access::{A11yNode, A11ySnapshot};
use crate::access_diff_text::diff_text;
use crate::access_id::NodeId;
use crate::access_role::{A11yValue, Role};
use crate::access_state::States;
use crate::access_text::TextInfo;
use crate::access_tree::A11yEvent;
use crate::geometry::Rect;

pub(crate) struct DiffResult {
    pub(crate) changed: bool,
    pub(crate) events: Vec<A11yEvent>,
    pub(crate) destroyed: Vec<NodeId>,
}

/// `diff_snapshots` derives the events between two snapshots. `ime_commit` is true only while an
/// input method commits, because a cleared marked range alone can't tell a commit from a cancel.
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
    let changed = !events.is_empty()
        || !nodes_equal(&prev.nodes, &next.nodes)
        || prev.focus != next.focus
        || prev.active_descendant != next.active_descendant;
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
    next_map: &HashMap<NodeId, &A11yNode>,
    explicit: &[A11yEvent],
    events: &mut Vec<A11yEvent>,
) {
    if prev.focus == next.focus {
        return;
    }
    match next.focus {
        Some(focus_id) => push_unique(events, explicit, A11yEvent::FocusChanged(focus_id)),
        None => {
            if let Some(old_id) = prev.focus {
                if next_map.contains_key(&old_id) {
                    push_unique(events, explicit, A11yEvent::StateChanged(old_id));
                }
            }
            push_unique(events, explicit, A11yEvent::FocusChanged(next.root));
        }
    }
}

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
    if let Some((container, active)) = next_pair {
        push_unique(
            events,
            explicit,
            A11yEvent::ActiveDescendantChanged {
                container,
                active: Some(active),
            },
        );
    } else if let Some((old_container, _)) = prev_pair {
        let survives = next.node(old_container).is_some();
        if survives && (next.focus == Some(old_container) || next.focus.is_none()) {
            push_unique(
                events,
                explicit,
                A11yEvent::ActiveDescendantChanged {
                    container: old_container,
                    active: None,
                },
            );
        }
    }
}

fn node_map(snapshot: &A11ySnapshot) -> HashMap<NodeId, &A11yNode> {
    snapshot.nodes.iter().map(|node| (node.id, node)).collect()
}

fn collect_destroyed(
    prev: &A11ySnapshot,
    next_map: &HashMap<NodeId, &A11yNode>,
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
    prev_map: &HashMap<NodeId, &A11yNode>,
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
    &'a HashMap<NodeId, &'n A11yNode>,
    &'a HashMap<NodeId, &'n A11yNode>,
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
    prev_map: &HashMap<NodeId, &A11yNode>,
    next_map: &HashMap<NodeId, &A11yNode>,
) -> bool {
    let old_set: HashSet<NodeId> = old_children.iter().copied().collect();
    let new_set: HashSet<NodeId> = new_children.iter().copied().collect();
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

fn nodes_equal(a: &[A11yNode], b: &[A11yNode]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| node_equal(x, y))
}

fn node_equal(a: &A11yNode, b: &A11yNode) -> bool {
    a.id == b.id
        && a.parent == b.parent
        && a.children == b.children
        && a.role == b.role
        && a.name == b.name
        && a.description == b.description
        && values_equal(&a.value, &b.value)
        && a.states == b.states
        && a.actions == b.actions
        && a.relations == b.relations
        && rect_equal(a.bounds, b.bounds)
        && opt_rect_equal(a.clip, b.clip)
        && opt_text_equal(&a.text, &b.text)
        && a.set_info == b.set_info
        && a.table_info == b.table_info
        && a.live == b.live
}

fn rect_equal(a: Rect, b: Rect) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.w.to_bits() == b.w.to_bits()
        && a.h.to_bits() == b.h.to_bits()
}

fn opt_rect_equal(a: Option<Rect>, b: Option<Rect>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => rect_equal(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn opt_text_equal(a: &Option<TextInfo>, b: &Option<TextInfo>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.value == y.value
                && x.selection == y.selection
                && x.caret == y.caret
                && x.marked_range == y.marked_range
                && x.attributes == y.attributes
                && x.char_bounds.len() == y.char_bounds.len()
                && x.char_bounds
                    .iter()
                    .zip(&y.char_bounds)
                    .all(|(r1, r2)| rect_equal(*r1, *r2))
        }
        (None, None) => true,
        _ => false,
    }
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
