//! This module serializes `A11yBridge` notification plans outside `STATE` borrows.

use std::cell::{Cell, RefCell};

use ofw_ui::States;

use crate::a11y::bridge::{PlannedPost, PostTarget, SyncPlan};
use crate::a11y::bridge_alloc::ensure_all_live_elements_outside_state;
use crate::a11y::notify;
use crate::app::{try_with_state, try_with_state_mut};
use crate::objc::{Id, OwnedObj};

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
    for PlannedPost { target, name } in posts {
        let Some(raw) = resolve_live_target(host_gen, sync_gen, allow_when_locked, target) else {
            break;
        };
        // SAFETY: `raw` is a live `OFWView` or `OFAccessibilityElement` owned by `STATE` on this
        // thread, and `owned` keeps it alive across notification delivery.
        let owned = unsafe { OwnedObj::retain(raw) };
        // SAFETY: `owned` holds a live retained accessibility object.
        unsafe { notify::post_notification(owned.as_ptr(), name) };
        drop(owned);
    }
    acknowledge_destroyed(host_gen, &destroyed_ids);
}

fn post_and_drop_retired(retired: Vec<OwnedObj>) {
    for elem in &retired {
        // SAFETY: `elem` stays retained in `retired` until after destruction posting finishes.
        unsafe { notify::post_notification(elem.as_ptr(), AX_UI_ELEMENT_DESTROYED) };
    }
    drop(retired);
}

fn acknowledge_destroyed(host_gen: u64, destroyed_ids: &[ofw_ui::NodeId]) {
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
    try_with_state(|s| {
        if !s.window_open || s.host_gen != host_gen || s.a11y.sync_gen() != sync_gen {
            return None;
        }
        let snap = s.app.a11y_snapshot();
        if snap.locked && !allow_when_locked {
            return None;
        }
        let raw = match target {
            PostTarget::View => s.view,
            PostTarget::Node(id) => {
                let visible = snap
                    .node(id)
                    .is_some_and(|n| !n.states.contains(States::INACCESSIBLE));
                if !visible {
                    return None;
                }
                s.a11y.element(id)
            }
        };
        (!raw.is_null()).then_some(raw)
    })
    .flatten()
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
