//! This module serializes `A11yBridge` notification plans outside `STATE` borrows.

use std::cell::{Cell, RefCell};

use ofw_ui::{NodeId, States};

use crate::a11y::bridge::{PlannedPost, PostTarget, SyncPlan};
use crate::a11y::bridge_alloc::ensure_all_live_elements_outside_state;
use crate::a11y::notify;
use crate::app::{try_with_state, try_with_state_mut};
use crate::objc::{class, sel, send_id_0, Id, OwnedObj};

const AX_UI_ELEMENT_DESTROYED: &str = "AXUIElementDestroyed";
const MAX_RESYNC_PASSES: usize = 8;

thread_local! {
    static SYNC_EXECUTING: Cell<bool> = const { Cell::new(false) };
    static SYNC_DIRTY: Cell<bool> = const { Cell::new(false) };
    static PENDING_PLANS: RefCell<Vec<SyncPlan>> = const { RefCell::new(Vec::new()) };
}

struct SyncExecGuard;

impl SyncExecGuard {
    fn enter() -> Option<SyncExecGuard> {
        SYNC_EXECUTING.with(|flag| (!flag.replace(true)).then_some(SyncExecGuard))
    }
}

impl Drop for SyncExecGuard {
    fn drop(&mut self) {
        SYNC_EXECUTING.with(|flag| flag.set(false));
    }
}

/// `sync_live_state` allocates missing proxies outside `STATE`, builds a pure Rust sync plan and
/// executes notifications serially without overlapping reentrant plans.
pub(crate) fn sync_live_state() {
    if SYNC_EXECUTING.with(Cell::get) {
        queue_reentrant_sync();
        return;
    }
    if let Some(plan) = prepare_next_sync_plan() {
        run_sync_plans(plan);
    }
}

/// `teardown_live_state` retires every cached proxy immediately and posts destruction notices
/// outside `STATE`, deferring execution if an outer sync plan is already running.
pub(crate) fn teardown_live_state() {
    let Some(plan) = try_with_state_mut(|s| s.a11y.prepare_teardown(s.host_gen, &mut s.app)) else {
        return;
    };
    if SYNC_EXECUTING.with(Cell::get) {
        PENDING_PLANS.with(|q| q.borrow_mut().push(plan));
        return;
    }
    run_sync_plans(plan);
}

fn queue_reentrant_sync() {
    let lock_plan = try_with_state_mut(|s| {
        (s.window_open && s.app.is_locked()).then(|| s.a11y.prepare_sync(s.host_gen, &mut s.app))
    })
    .flatten();
    if let Some(plan) = lock_plan {
        PENDING_PLANS.with(|q| q.borrow_mut().push(plan));
    } else {
        SYNC_DIRTY.with(|dirty| dirty.set(true));
    }
}

fn prepare_next_sync_plan() -> Option<SyncPlan> {
    ensure_all_live_elements_outside_state();
    try_with_state_mut(|s| {
        s.window_open
            .then(|| s.a11y.prepare_sync(s.host_gen, &mut s.app))
    })
    .flatten()
}

fn run_sync_plans(first: SyncPlan) {
    let Some(_guard) = SyncExecGuard::enter() else {
        PENDING_PLANS.with(|q| q.borrow_mut().push(first));
        return;
    };
    execute_plan(first);
    let mut passes = 0;
    loop {
        while let Some(next) = take_pending_plan() {
            execute_plan(next);
        }
        let dirty = SYNC_DIRTY.with(|flag| flag.replace(false));
        if !dirty || passes >= MAX_RESYNC_PASSES {
            break;
        }
        passes += 1;
        if let Some(plan) = prepare_next_sync_plan() {
            execute_plan(plan);
        }
    }
}

fn take_pending_plan() -> Option<SyncPlan> {
    PENDING_PLANS.with(|q| {
        let mut list = q.borrow_mut();
        (!list.is_empty()).then(|| list.remove(0))
    })
}

fn execute_plan(plan: SyncPlan) {
    let SyncPlan {
        host_gen,
        sync_gen,
        allow_when_locked,
        posts,
        retired,
        destroyed_ids,
    } = plan;
    post_and_drop_retired(retired);
    for post in posts {
        let Some(raw) = resolve_live_target(host_gen, sync_gen, allow_when_locked, post.target)
        else {
            break;
        };
        deliver_planned_post(host_gen, sync_gen, allow_when_locked, raw, &post);
    }
    acknowledge_destroyed(host_gen, &destroyed_ids);
}

fn deliver_planned_post(
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
    raw: Id,
    post: &PlannedPost,
) {
    // SAFETY: `raw` is a live `OFWView`, `NSApplication` or `OFAccessibilityElement` on this
    // thread; retaining keeps it valid across notification delivery.
    let owned = unsafe { OwnedObj::retain(raw) };
    if post.user_info_nodes.is_empty() {
        // SAFETY: `owned` holds a live retained accessibility object.
        unsafe { notify::post_notification(owned.as_ptr(), post.name) };
    } else {
        let info_objs =
            resolve_user_info_objs(host_gen, sync_gen, allow_when_locked, &post.user_info_nodes);
        let ptrs: Vec<Id> = info_objs.iter().map(OwnedObj::as_ptr).collect();
        // SAFETY: `owned` and every pointer in `ptrs` are retained live accessibility objects.
        unsafe { notify::post_notification_with_elements(owned.as_ptr(), post.name, &ptrs) };
        drop(info_objs);
    }
    drop(owned);
}

fn resolve_user_info_objs(
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
    ids: &[NodeId],
) -> Vec<OwnedObj> {
    let raw_ptrs = try_with_state(|s| {
        let ok = s.window_open && s.host_gen == host_gen && s.a11y.sync_gen() == sync_gen;
        if !ok {
            return Vec::new();
        }
        let snap = s.app.a11y_snapshot();
        if snap.locked && !allow_when_locked {
            return Vec::new();
        }
        visible_element_ptrs(s, &snap, ids)
    })
    .unwrap_or_default();
    raw_ptrs
        .into_iter()
        // SAFETY: Each pointer is a live `OFAccessibilityElement` cached by `STATE` on main thread.
        .map(|ptr| unsafe { OwnedObj::retain(ptr) })
        .collect()
}

fn visible_element_ptrs(
    state: &crate::app::AppState,
    snap: &ofw_ui::A11ySnapshot,
    ids: &[NodeId],
) -> Vec<Id> {
    ids.iter()
        .filter_map(|&id| {
            let visible = snap
                .node(id)
                .is_some_and(|n| !n.states.contains(States::INACCESSIBLE));
            let ptr = if visible {
                state.a11y.element(id)
            } else {
                crate::objc::NIL
            };
            (!ptr.is_null()).then_some(ptr)
        })
        .collect()
}

fn post_and_drop_retired(retired: Vec<OwnedObj>) {
    for elem in &retired {
        // SAFETY: `elem` stays retained in `retired` until after destruction posting finishes.
        unsafe { notify::post_notification(elem.as_ptr(), AX_UI_ELEMENT_DESTROYED) };
    }
    drop(retired);
}

fn acknowledge_destroyed(host_gen: u64, destroyed_ids: &[NodeId]) {
    if !destroyed_ids.is_empty() {
        try_with_state_mut(|s| {
            if s.host_gen == host_gen {
                s.app.release_destroyed_a11y(destroyed_ids);
            }
        });
    }
}

fn resolve_live_target(
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
    target: PostTarget,
) -> Option<Id> {
    let checked = try_with_state(|s| {
        if !s.window_open || s.host_gen != host_gen || s.a11y.sync_gen() != sync_gen {
            return None;
        }
        let snap = s.app.a11y_snapshot();
        if snap.locked && !allow_when_locked {
            return None;
        }
        resolve_target_ptr(s, &snap, target)
    })
    .flatten()?;
    let raw = match checked {
        Some(ptr) => ptr,
        // SAFETY: `NSApplication.sharedApplication` returns the live shared `NSApplication`.
        None => unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) },
    };
    (!raw.is_null()).then_some(raw)
}

fn resolve_target_ptr(
    state: &crate::app::AppState,
    snap: &ofw_ui::A11ySnapshot,
    target: PostTarget,
) -> Option<Option<Id>> {
    match target {
        PostTarget::View => Some(Some(state.view)),
        PostTarget::Application => Some(None),
        PostTarget::Node(id) => {
            let vis = snap
                .node(id)
                .is_some_and(|n| !n.states.contains(States::INACCESSIBLE));
            let raw = if vis {
                state.a11y.element(id)
            } else {
                crate::objc::NIL
            };
            (!raw.is_null()).then_some(Some(raw))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_exec_guard_prevents_overlapping_execution() {
        let outer = SyncExecGuard::enter();
        assert!(outer.is_some());
        assert!(SyncExecGuard::enter().is_none());
        drop(outer);
        assert!(SyncExecGuard::enter().is_some());
    }
}
