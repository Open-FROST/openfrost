//! This module maintains the live `OFAccessibilityElement` map and runs two-phase notification syncs.

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yEvent, A11ySnapshot, App, NodeId, States};

use crate::a11y::notify;
use crate::a11y::objc_ext::retain_owned;
use crate::a11y::runtime::create_element;
use crate::app::with_state_mut;
use crate::objc::{Id, OwnedObj, NIL};

const AX_UI_ELEMENT_DESTROYED: &str = "AXUIElementDestroyed";
const AX_LAYOUT_CHANGED: &str = "AXLayoutChanged";
const MODAL_COALESCE_THRESHOLD: usize = 4;

/// `SyncPlan` holds retained notification targets and retired elements ready to execute outside
/// any `STATE` borrow.
pub(crate) struct SyncPlan {
    posts: Vec<(OwnedObj, &'static str)>,
    retired: Vec<OwnedObj>,
    destroyed_ids: Vec<NodeId>,
}

impl SyncPlan {
    /// `execute` posts every queued notification before dropping retired elements and releasing
    /// them, returning the retired node identifiers to acknowledge in `App`.
    pub(crate) fn execute(self) -> Vec<NodeId> {
        let SyncPlan {
            posts,
            retired,
            destroyed_ids,
        } = self;
        for (target, name) in &posts {
            // SAFETY: Each target is retained inside `posts` until after posting finishes.
            unsafe { notify::post_notification(target.as_ptr(), name) };
        }
        // Dropping `posts` and `retired` sends `release` strictly after destruction posts.
        drop(posts);
        drop(retired);
        destroyed_ids
    }
}

/// `A11yBridge` owns one retained `OFAccessibilityElement` per live non-root [`NodeId`].
pub(crate) struct A11yBridge {
    elements: BTreeMap<NodeId, OwnedObj>,
    view: Id,
    window: Id,
    was_locked: bool,
    had_modal: bool,
}

impl A11yBridge {
    pub(crate) fn new() -> A11yBridge {
        A11yBridge {
            elements: BTreeMap::new(),
            view: NIL,
            window: NIL,
            was_locked: false,
            had_modal: false,
        }
    }

    pub(crate) fn element(&self, id: NodeId) -> Id {
        self.elements.get(&id).map_or(NIL, OwnedObj::as_ptr)
    }

    pub(crate) fn ensure_element(&mut self, id: NodeId) -> Id {
        self.elements
            .entry(id)
            .or_insert_with(|| create_element(id))
            .as_ptr()
    }

    pub(crate) fn len(&self) -> usize {
        self.elements.len()
    }

    /// `prepare_sync` reconciles cached elements against `app`'s latest snapshot and collects
    /// notifications to post once the caller drops any `STATE` borrow.
    pub(crate) fn prepare_sync(&mut self, app: &mut App, view: Id, window: Id) -> SyncPlan {
        self.view = view;
        self.window = window;
        let events = app.take_a11y_events();
        let snapshot = app.a11y_snapshot();
        let destroyed_ids = collect_destroyed_ids(&events);
        if snapshot.locked {
            return self.prepare_lock_teardown(view, destroyed_ids);
        }
        self.prepare_unlocked_sync(&events, &snapshot, view, destroyed_ids)
    }

    /// `prepare_teardown` schedules destruction of every cached element when the window closes.
    pub(crate) fn prepare_teardown(&mut self, app: &mut App) -> SyncPlan {
        let destroyed_ids = collect_destroyed_ids(&app.take_a11y_events());
        let (mut posts, mut retired) = (Vec::new(), Vec::new());
        self.drain_all_elements(&mut posts, &mut retired);
        self.view = NIL;
        self.window = NIL;
        self.was_locked = false;
        self.had_modal = false;
        SyncPlan {
            posts,
            retired,
            destroyed_ids,
        }
    }

    fn prepare_unlocked_sync(
        &mut self,
        events: &[A11yEvent],
        snapshot: &A11ySnapshot,
        view: Id,
        destroyed_ids: Vec<NodeId>,
    ) -> SyncPlan {
        let (mut posts, mut retired) = (Vec::new(), Vec::new());
        let live = ensure_live_elements(&mut self.elements, snapshot);
        self.retire_dead(&destroyed_ids, &live, &mut posts, &mut retired);
        let has_modal = snapshot
            .nodes
            .iter()
            .any(|n| n.states.contains(States::MODAL));
        let coalesce = should_coalesce_state(events, self.had_modal, has_modal, self.was_locked);
        if (self.was_locked || coalesce) && !view.is_null() {
            // SAFETY: `view` is the live `OFWView` owned by `STATE`.
            posts.push((unsafe { retain_owned(view) }, AX_LAYOUT_CHANGED));
        }
        notify::collect_event_posts(events, snapshot, &self.elements, view, coalesce, &mut posts);
        self.was_locked = false;
        self.had_modal = has_modal;
        SyncPlan {
            posts,
            retired,
            destroyed_ids,
        }
    }

    fn prepare_lock_teardown(&mut self, view: Id, destroyed_ids: Vec<NodeId>) -> SyncPlan {
        let (mut posts, mut retired) = (Vec::new(), Vec::new());
        self.drain_all_elements(&mut posts, &mut retired);
        if (!self.was_locked || !retired.is_empty()) && !view.is_null() {
            // SAFETY: `view` is the live `OFWView` owned by `STATE`.
            posts.push((unsafe { retain_owned(view) }, AX_LAYOUT_CHANGED));
        }
        self.was_locked = true;
        self.had_modal = false;
        SyncPlan {
            posts,
            retired,
            destroyed_ids,
        }
    }

    fn retire_dead(
        &mut self,
        destroyed_ids: &[NodeId],
        live: &BTreeSet<NodeId>,
        posts: &mut Vec<(OwnedObj, &'static str)>,
        retired: &mut Vec<OwnedObj>,
    ) {
        for &id in destroyed_ids {
            if !live.contains(&id) {
                self.retire_one(id, posts, retired);
            }
        }
        let stale: Vec<NodeId> = self
            .elements
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        for id in stale {
            self.retire_one(id, posts, retired);
        }
    }

    fn retire_one(
        &mut self,
        id: NodeId,
        posts: &mut Vec<(OwnedObj, &'static str)>,
        retired: &mut Vec<OwnedObj>,
    ) {
        if let Some(elem) = self.elements.remove(&id) {
            queue_retired(elem, posts, retired);
        }
    }

    fn drain_all_elements(
        &mut self,
        posts: &mut Vec<(OwnedObj, &'static str)>,
        retired: &mut Vec<OwnedObj>,
    ) {
        for (_, elem) in std::mem::take(&mut self.elements) {
            queue_retired(elem, posts, retired);
        }
    }
}

fn queue_retired(
    elem: OwnedObj,
    posts: &mut Vec<(OwnedObj, &'static str)>,
    retired: &mut Vec<OwnedObj>,
) {
    // SAFETY: `elem` stays alive inside `retired` until after notifications post.
    posts.push((
        unsafe { retain_owned(elem.as_ptr()) },
        AX_UI_ELEMENT_DESTROYED,
    ));
    retired.push(elem);
}

fn ensure_live_elements(
    elements: &mut BTreeMap<NodeId, OwnedObj>,
    snapshot: &A11ySnapshot,
) -> BTreeSet<NodeId> {
    let mut live = BTreeSet::new();
    for node in &snapshot.nodes {
        if node.id != snapshot.root {
            live.insert(node.id);
            elements
                .entry(node.id)
                .or_insert_with(|| create_element(node.id));
        }
    }
    live
}

fn collect_destroyed_ids(events: &[A11yEvent]) -> Vec<NodeId> {
    events
        .iter()
        .filter_map(|ev| match ev {
            A11yEvent::Destroyed(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn should_coalesce_state(
    events: &[A11yEvent],
    had_modal: bool,
    has_modal: bool,
    was_locked: bool,
) -> bool {
    let state_count = events
        .iter()
        .filter(|ev| matches!(ev, A11yEvent::StateChanged(_)))
        .count();
    state_count > MODAL_COALESCE_THRESHOLD && (had_modal != has_modal || has_modal || was_locked)
}

/// `sync_live_state` syncs the main-thread `A11yBridge`, posts notifications outside `STATE`,
/// and acknowledges retired node ids in `App`.
pub(crate) fn sync_live_state() {
    let plan = with_state_mut(|s| {
        s.window_open
            .then(|| s.a11y.prepare_sync(&mut s.app, s.view, s.window))
    })
    .flatten();
    run_sync_plan(plan);
}

/// `teardown_live_state` destroys every cached element, posts destruction notifications outside
/// `STATE`, and acknowledges retired node ids in `App`.
pub(crate) fn teardown_live_state() {
    let plan = with_state_mut(|s| s.a11y.prepare_teardown(&mut s.app));
    run_sync_plan(plan);
}

fn run_sync_plan(plan: Option<SyncPlan>) {
    if let Some(plan) = plan {
        let destroyed = plan.execute();
        if !destroyed.is_empty() {
            with_state_mut(|s| s.app.release_destroyed_a11y(&destroyed));
        }
    }
}
