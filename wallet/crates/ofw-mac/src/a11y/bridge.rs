//! This module maintains the live `OFAccessibilityElement` map and builds pure Rust sync plans.

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{A11yEvent, A11ySnapshot, App, NodeId, States};

pub(crate) use crate::a11y::notify_state::{PlannedPost, PostTarget, PrevA11yState};
use crate::a11y::runtime::invalidate_element;
use crate::objc::{Id, OwnedObj, NIL};

const AX_LAYOUT_CHANGED: &str = "AXLayoutChanged";
const MODAL_COALESCE_THRESHOLD: usize = 4;

/// `SyncPlan` holds retired elements and logical notification targets executed outside `STATE`.
pub(crate) struct SyncPlan {
    pub(crate) host_gen: u64,
    pub(crate) sync_gen: u64,
    pub(crate) allow_when_locked: bool,
    pub(crate) posts: Vec<PlannedPost>,
    pub(crate) retired: Vec<OwnedObj>,
    pub(crate) destroyed_ids: Vec<NodeId>,
}

/// `A11yBridge` owns one retained `OFAccessibilityElement` per live non-root [`NodeId`].
pub(crate) struct A11yBridge {
    elements: BTreeMap<NodeId, OwnedObj>,
    action_tokens: BTreeMap<(NodeId, String), u64>,
    action_by_token: BTreeMap<u64, (NodeId, String)>,
    next_action_token: u64,
    prev: PrevA11yState,
    was_locked: bool,
    had_modal: bool,
    sync_gen: u64,
}

impl A11yBridge {
    pub(crate) fn new() -> A11yBridge {
        A11yBridge {
            elements: BTreeMap::new(),
            action_tokens: BTreeMap::new(),
            action_by_token: BTreeMap::new(),
            next_action_token: 1,
            prev: PrevA11yState::default(),
            was_locked: false,
            had_modal: false,
            sync_gen: 0,
        }
    }

    pub(crate) fn element(&self, id: NodeId) -> Id {
        self.elements.get(&id).map_or(NIL, OwnedObj::as_ptr)
    }

    pub(crate) fn sync_gen(&self) -> u64 {
        self.sync_gen
    }

    pub(crate) fn len(&self) -> usize {
        self.elements.len()
    }

    pub(crate) fn register_custom_action(&mut self, node_id: NodeId, action_id: String) -> u64 {
        let key = (node_id, action_id);
        if let Some(&token) = self.action_tokens.get(&key) {
            return token;
        }
        let token = self.next_action_token;
        self.next_action_token = self.next_action_token.wrapping_add(1).max(1);
        self.action_by_token.insert(token, key.clone());
        self.action_tokens.insert(key, token);
        token
    }

    pub(crate) fn lookup_custom_action(&self, token: u64) -> Option<(NodeId, String)> {
        self.action_by_token.get(&token).cloned()
    }

    /// `missing_live_ids` lists non-root snapshot ids that have no cached element yet.
    pub(crate) fn missing_live_ids(&self, snapshot: &A11ySnapshot) -> Vec<NodeId> {
        snapshot
            .nodes
            .iter()
            .map(|n| n.id)
            .filter(|&id| id != snapshot.root && !self.elements.contains_key(&id))
            .collect()
    }

    /// `install_created` stores `elem` for `id` if absent, returning `Some(elem)` as surplus to
    /// drop outside any `STATE` borrow when `id` already exists.
    pub(crate) fn install_created(&mut self, id: NodeId, elem: OwnedObj) -> Option<OwnedObj> {
        if self.elements.contains_key(&id) {
            return Some(elem);
        }
        self.elements.insert(id, elem);
        None
    }

    /// `prepare_sync` reconciles cached elements against `app`'s latest snapshot using zero
    /// Objective-C calls so callers never allocate, retain or release under `STATE` `RefMut`.
    pub(crate) fn prepare_sync(&mut self, host_gen: u64, app: &mut App) -> SyncPlan {
        let events = app.take_a11y_events();
        let snapshot = app.a11y_snapshot();
        let destroyed_ids = collect_destroyed_ids(&events);
        if snapshot.locked {
            return self.prepare_lock_teardown(host_gen, destroyed_ids);
        }
        self.prepare_unlocked_sync(host_gen, &events, &snapshot, destroyed_ids)
    }

    /// `prepare_teardown` retires every cached element without Objective-C messaging.
    pub(crate) fn prepare_teardown(&mut self, host_gen: u64, app: &mut App) -> SyncPlan {
        let destroyed_ids = collect_destroyed_ids(&app.take_a11y_events());
        let retired = self.retire_all();
        self.was_locked = false;
        self.had_modal = false;
        self.sync_gen = self.sync_gen.wrapping_add(1);
        SyncPlan {
            host_gen,
            sync_gen: self.sync_gen,
            allow_when_locked: true,
            posts: Vec::new(),
            retired,
            destroyed_ids,
        }
    }

    fn prepare_unlocked_sync(
        &mut self,
        host_gen: u64,
        events: &[A11yEvent],
        snapshot: &A11ySnapshot,
        destroyed_ids: Vec<NodeId>,
    ) -> SyncPlan {
        let retired = self.retire_stale(&live_node_ids(snapshot));
        let has_modal = snapshot
            .nodes
            .iter()
            .any(|n| n.states.contains(States::MODAL));
        let coalesce = should_coalesce_state(events, self.had_modal, has_modal, self.was_locked);
        let posts = self
            .prev
            .plan_posts(events, snapshot, self.was_locked, coalesce);
        self.was_locked = false;
        self.had_modal = has_modal;
        self.sync_gen = self.sync_gen.wrapping_add(1);
        SyncPlan {
            host_gen,
            sync_gen: self.sync_gen,
            allow_when_locked: false,
            posts,
            retired,
            destroyed_ids,
        }
    }

    fn prepare_lock_teardown(&mut self, host_gen: u64, destroyed_ids: Vec<NodeId>) -> SyncPlan {
        let retired = self.retire_all();
        let mut posts = Vec::new();
        if !self.was_locked || !retired.is_empty() {
            posts.push(PlannedPost::simple(PostTarget::View, AX_LAYOUT_CHANGED));
        }
        self.was_locked = true;
        self.had_modal = false;
        self.sync_gen = self.sync_gen.wrapping_add(1);
        SyncPlan {
            host_gen,
            sync_gen: self.sync_gen,
            allow_when_locked: true,
            posts,
            retired,
            destroyed_ids,
        }
    }

    fn retire_all(&mut self) -> Vec<OwnedObj> {
        self.action_tokens.clear();
        self.action_by_token.clear();
        self.prev.clear();
        let mut retired = Vec::with_capacity(self.elements.len());
        for (_, elem) in std::mem::take(&mut self.elements) {
            invalidate_element(&elem);
            retired.push(elem);
        }
        retired
    }

    fn retire_stale(&mut self, live: &BTreeSet<NodeId>) -> Vec<OwnedObj> {
        let stale: Vec<NodeId> = self
            .elements
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        let mut retired = Vec::with_capacity(stale.len());
        for id in stale {
            self.purge_actions_for(id);
            if let Some(elem) = self.elements.remove(&id) {
                invalidate_element(&elem);
                retired.push(elem);
            }
        }
        retired
    }

    fn purge_actions_for(&mut self, id: NodeId) {
        let keys: Vec<(NodeId, String)> = self
            .action_tokens
            .keys()
            .filter(|(nid, _)| *nid == id)
            .cloned()
            .collect();
        for key in keys {
            if let Some(token) = self.action_tokens.remove(&key) {
                self.action_by_token.remove(&token);
            }
        }
    }
}

fn live_node_ids(snapshot: &A11ySnapshot) -> BTreeSet<NodeId> {
    snapshot
        .nodes
        .iter()
        .map(|n| n.id)
        .filter(|&id| id != snapshot.root)
        .collect()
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
    state_count > MODAL_COALESCE_THRESHOLD && (had_modal != has_modal || was_locked)
}
