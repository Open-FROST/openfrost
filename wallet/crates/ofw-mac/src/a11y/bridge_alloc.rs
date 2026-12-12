//! This module allocates `OFAccessibilityElement` proxies strictly outside `STATE` borrows.

use std::collections::BTreeSet;

use ofw_ui::{A11ySnapshot, NodeId, States};

use crate::a11y::runtime::create_element;
use crate::a11y::A11yBridge;
use crate::app::{try_with_state, try_with_state_mut};
use crate::objc::{Id, OwnedObj};

const MAX_ALLOC_PASSES: usize = 4;

/// `ensure_elements_for` allocates any missing visible non-root proxies outside `STATE` and
/// returns their live raw pointers on this thread.
pub(crate) fn ensure_elements_for(ids: &[NodeId]) -> Vec<Id> {
    if ids.is_empty() {
        return Vec::new();
    }
    let Some((host_gen, missing)) = collect_missing_visible(ids) else {
        return Vec::new();
    };
    let created: Vec<(NodeId, OwnedObj)> = missing
        .into_iter()
        .map(|id| (id, create_element(id)))
        .collect();
    let (ptrs, surplus) = install_and_collect_ptrs(host_gen, ids, created);
    drop(surplus);
    ptrs
}

/// `ensure_all_live_elements_outside_state` allocates proxies for every live non-root snapshot
/// node outside any `STATE` borrow.
pub(crate) fn ensure_all_live_elements_outside_state() {
    for _ in 0..MAX_ALLOC_PASSES {
        let missing = try_with_state(|state| {
            if !state.window_open {
                return None;
            }
            let snap = state.app.a11y_snapshot();
            if snap.locked {
                return None;
            }
            let ids = state.a11y.missing_live_ids(&snap);
            (!ids.is_empty()).then_some((state.host_gen, ids))
        })
        .flatten();
        let Some((host_gen, ids)) = missing else {
            return;
        };
        let created: Vec<(NodeId, OwnedObj)> =
            ids.into_iter().map(|id| (id, create_element(id))).collect();
        drop(install_live_created(host_gen, created));
    }
}

fn collect_missing_visible(ids: &[NodeId]) -> Option<(u64, Vec<NodeId>)> {
    try_with_state(|state| {
        if !state.window_open {
            return None;
        }
        let snap = state.app.a11y_snapshot();
        if snap.locked {
            return None;
        }
        let mut seen = BTreeSet::new();
        let mut missing = Vec::new();
        for &id in ids {
            let visible = id != snap.root
                && snap
                    .node(id)
                    .is_some_and(|n| !n.states.contains(States::INACCESSIBLE));
            if visible && state.a11y.element(id).is_null() && seen.insert(id) {
                missing.push(id);
            }
        }
        Some((state.host_gen, missing))
    })
    .flatten()
}

fn install_and_collect_ptrs(
    host_gen: u64,
    ids: &[NodeId],
    created: Vec<(NodeId, OwnedObj)>,
) -> (Vec<Id>, Vec<OwnedObj>) {
    let mut created_opt = Some(created);
    let installed = try_with_state_mut(|state| {
        let items = created_opt.take().unwrap_or_default();
        if !state.window_open || state.host_gen != host_gen {
            return (Vec::new(), unwrap_objs(items));
        }
        let snap = state.app.a11y_snapshot();
        if snap.locked {
            return (Vec::new(), unwrap_objs(items));
        }
        let surplus = insert_created_into_bridge(&mut state.a11y, &snap, items);
        let ptrs = collect_visible_ptrs(&state.a11y, &snap, ids);
        (ptrs, surplus)
    });
    installed.unwrap_or_else(|| (Vec::new(), unwrap_objs(created_opt.unwrap_or_default())))
}

fn install_live_created(host_gen: u64, created: Vec<(NodeId, OwnedObj)>) -> Vec<OwnedObj> {
    let mut created_opt = Some(created);
    let surplus = try_with_state_mut(|state| {
        let items = created_opt.take().unwrap_or_default();
        if !state.window_open || state.host_gen != host_gen {
            return unwrap_objs(items);
        }
        let snap = state.app.a11y_snapshot();
        if snap.locked {
            return unwrap_objs(items);
        }
        insert_created_into_bridge(&mut state.a11y, &snap, items)
    });
    surplus.unwrap_or_else(|| unwrap_objs(created_opt.unwrap_or_default()))
}

fn insert_created_into_bridge(
    bridge: &mut A11yBridge,
    snap: &A11ySnapshot,
    items: Vec<(NodeId, OwnedObj)>,
) -> Vec<OwnedObj> {
    let mut surplus = Vec::new();
    for (id, elem) in items {
        if id == snap.root || snap.node(id).is_none() {
            surplus.push(elem);
        } else if let Some(extra) = bridge.install_created(id, elem) {
            surplus.push(extra);
        }
    }
    surplus
}

fn collect_visible_ptrs(bridge: &A11yBridge, snap: &A11ySnapshot, ids: &[NodeId]) -> Vec<Id> {
    ids.iter()
        .copied()
        .filter(|&id| {
            id != snap.root
                && snap
                    .node(id)
                    .is_some_and(|n| !n.states.contains(States::INACCESSIBLE))
        })
        .map(|id| bridge.element(id))
        .filter(|p| !p.is_null())
        .collect()
}

fn unwrap_objs(items: Vec<(NodeId, OwnedObj)>) -> Vec<OwnedObj> {
    items.into_iter().map(|(_, obj)| obj).collect()
}
