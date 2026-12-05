//! This module allocates persistent accessibility node identifiers and manages delayed
//! retirement until platform bridges release destroyed elements.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

/// Dynamic widget identifiers start at bit 48 so they never collide with per-map persistent IDs.
const DYNAMIC_ID_BASE: u64 = 1 << 48;
/// Persistent map identifiers start at one so zero is never a valid node identifier.
const FIRST_MAP_ID: u64 = 1;

static NEXT_DYNAMIC_ID: AtomicU64 = AtomicU64::new(DYNAMIC_ID_BASE);

/// `NodeId` is a stable, non-zero identifier for a widget or semantic accessibility node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub(crate) u64);

impl NodeId {
    /// `next` allocates a fresh monotonic identifier from the internal allocator.
    pub fn next() -> NodeId {
        NodeId(NEXT_DYNAMIC_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// `raw` returns the underlying numeric identifier.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// `A11yKey` is a persistent widget or wallet-model key that maps onto a stable [`NodeId`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum A11yKey {
    /// This key belongs to a named widget or landmark container.
    Widget(String),
    /// This key derives from a durable wallet record such as a table row.
    Model {
        /// This namespace separates distinct record collections.
        kind: String,
        /// This durable record identifier survives sorting and scrolling.
        id: u64,
    },
    /// This key identifies a stable child slot attached to a parent key.
    Part {
        /// This key identifies the owning parent node.
        parent: Box<A11yKey>,
        /// This name identifies the child slot within the parent.
        part: String,
    },
}

impl A11yKey {
    /// `widget` creates a persistent widget key.
    pub fn widget(name: impl Into<String>) -> A11yKey {
        A11yKey::Widget(name.into())
    }

    /// `model` creates a persistent wallet-model key.
    pub fn model(kind: impl Into<String>, id: u64) -> A11yKey {
        A11yKey::Model {
            kind: kind.into(),
            id,
        }
    }

    /// `part` derives a stable child key beneath this key.
    pub fn part(self, part: impl Into<String>) -> A11yKey {
        A11yKey::Part {
            parent: Box::new(self),
            part: part.into(),
        }
    }
}

/// `NodeIdMap` maps persistent [`A11yKey`] values to stable [`NodeId`]s and keeps retired
/// identifiers reserved until the platform bridge releases them after destruction.
#[derive(Clone, Debug)]
pub struct NodeIdMap {
    active: HashMap<A11yKey, NodeId>,
    reverse: HashMap<NodeId, A11yKey>,
    retired: HashSet<NodeId>,
    next_id: u64,
}

impl Default for NodeIdMap {
    fn default() -> NodeIdMap {
        NodeIdMap::new()
    }
}

impl NodeIdMap {
    /// `new` creates an empty identifier map starting at identifier `1`.
    pub fn new() -> NodeIdMap {
        NodeIdMap {
            active: HashMap::new(),
            reverse: HashMap::new(),
            retired: HashSet::new(),
            next_id: FIRST_MAP_ID,
        }
    }

    /// `id_for_key` returns the active [`NodeId`] for `key`, allocating a fresh identifier when
    /// none is active.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        if let Some(&id) = self.active.get(&key) {
            return id;
        }
        let id = self.allocate_fresh();
        self.active.insert(key.clone(), id);
        self.reverse.insert(id, key);
        id
    }

    /// `lookup` returns the active [`NodeId`] mapped to `key`, if present.
    pub fn lookup(&self, key: &A11yKey) -> Option<NodeId> {
        self.active.get(key).copied()
    }

    /// `retire` removes an active identifier and reserves that number until [`NodeIdMap::release`]
    /// confirms bridge cleanup.
    pub fn retire(&mut self, id: NodeId) -> bool {
        let was_active = if let Some(key) = self.reverse.remove(&id) {
            self.active.remove(&key);
            true
        } else {
            false
        };
        let newly_retired = self.retired.insert(id);
        was_active || newly_retired
    }

    /// `release` marks a previously retired identifier as released by the platform bridge.
    pub fn release(&mut self, id: NodeId) -> bool {
        self.retired.remove(&id)
    }

    /// `is_retired` reports whether `id` is currently retired and awaiting bridge release.
    pub fn is_retired(&self, id: NodeId) -> bool {
        self.retired.contains(&id)
    }

    /// `pending_release` returns every retired identifier awaiting bridge release, sorted by id.
    pub fn pending_release(&self) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self.retired.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub(crate) fn reserve_existing(&mut self, id: NodeId) {
        if id.0 < DYNAMIC_ID_BASE && id.0 >= self.next_id {
            self.next_id = id.0.saturating_add(1);
        }
    }

    fn allocate_fresh(&mut self) -> NodeId {
        loop {
            let candidate = NodeId(self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            if !self.reverse.contains_key(&candidate) && !self.retired.contains(&candidate) {
                return candidate;
            }
        }
    }
}
