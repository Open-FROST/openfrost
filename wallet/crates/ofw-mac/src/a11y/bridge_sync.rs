//! This module serializes `A11yBridge` notification plans outside `STATE` borrows.

use std::cell::{Cell, RefCell};

use ofw_ui::NodeId;

use crate::a11y::bridge::{PlannedPost, SyncPlan};
use crate::a11y::bridge_alloc::ensure_all_live_elements_outside_state;
use crate::a11y::bridge_target::{resolve_live_target, resolve_user_info_objs, TargetLookup};
use crate::a11y::notify;
use crate::app::try_with_state_mut;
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
        SYNC_EXECUTING.with(|flag| (!flag.replace(true)).then(|| SyncExecGuard))
    }
}

impl Drop for SyncExecGuard {
    fn drop(&mut self) {
        SYNC_EXECUTING.with(|flag| flag.set(false));
    }
}

/// Intermediate preference layouts may never appear on screen.
pub(crate) fn sync_after_frame() {
    try_with_state_mut(|s| s.preference_frame_pending = false);
    sync_live_state();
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

/// `lock_teardown_live_state` retires cached proxies for a step that saw a lock while preserving
/// `was_locked` so the next unlocked sync restores layout and focus notifications.
pub(crate) fn lock_teardown_live_state() {
    let Some(plan) = try_with_state_mut(|s| s.a11y.prepare_lock_teardown_sync(s.host_gen)) else {
        return;
    };
    enqueue_or_run(plan);
}

/// `teardown_live_state` retires every cached proxy immediately and posts destruction notices
/// outside `STATE`, deferring execution if an outer sync plan is already running.
pub(crate) fn teardown_live_state() {
    let Some(plan) = try_with_state_mut(|s| s.a11y.prepare_teardown(s.host_gen, &mut s.app)) else {
        return;
    };
    enqueue_or_run(plan);
}

fn enqueue_or_run(plan: SyncPlan) {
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
        (s.window_open && (!s.preference_frame_pending || s.app.is_locked()))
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
        if !take_resync(passes) {
            break;
        }
        passes += 1;
        if let Some(plan) = prepare_next_sync_plan() {
            execute_plan(plan);
        }
    }
}

/// `take_resync` consumes the dirty flag only while passes remain, so a sync that stops at the
/// pass limit leaves the flag set and the next sync entry still reconciles.
fn take_resync(passes: usize) -> bool {
    passes < MAX_RESYNC_PASSES && SYNC_DIRTY.with(|flag| flag.replace(false))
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
        match resolve_live_target(host_gen, sync_gen, allow_when_locked, &post) {
            TargetLookup::Live(raw) => {
                deliver_planned_post(host_gen, sync_gen, allow_when_locked, raw, &post);
            }
            TargetLookup::Skip => continue,
            TargetLookup::Abort => break,
        }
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
    record_headless_post(post.name);
}

fn record_headless_post(name: &'static str) {
    try_with_state_mut(|s| {
        if s.headless {
            s.headless_effects.posted.push(name);
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_exec_guard_prevents_overlapping_execution() {
        let outer = SyncExecGuard::enter();
        assert!(outer.is_some());
        assert!(SyncExecGuard::enter().is_none());
        assert!(SyncExecGuard::enter().is_none());
        drop(outer);
        assert!(SyncExecGuard::enter().is_some());
    }

    #[test]
    fn resync_at_the_pass_limit_keeps_the_dirty_flag() {
        SYNC_DIRTY.with(|flag| flag.set(true));
        assert!(!take_resync(MAX_RESYNC_PASSES));
        assert!(SYNC_DIRTY.with(Cell::get));
        assert!(take_resync(0));
        assert!(!take_resync(0));
    }
}
