//! This module allocates persistent accessibility node identifiers and manages delayed
//! retirement until platform bridges release destroyed elements.

use std::collections::{BTreeMap, BTreeSet};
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

    pub(crate) const fn derived_part(self) -> NodeId {
        // Bit 63 sits above both persistent map ids and dynamic ids, so derived stops never collide.
        NodeId(self.0 | (1 << 63))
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
    active: BTreeMap<A11yKey, NodeId>,
    reverse: BTreeMap<NodeId, A11yKey>,
    retired: BTreeMap<NodeId, Option<A11yKey>>,
    released: BTreeMap<A11yKey, NodeId>,
    released_reverse: BTreeMap<NodeId, A11yKey>,
    retired_aliases: BTreeMap<NodeId, NodeId>,
    alias_reverse: BTreeMap<NodeId, NodeId>,
    synthetic_window: Option<NodeId>,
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
            active: BTreeMap::new(),
            reverse: BTreeMap::new(),
            retired: BTreeMap::new(),
            released: BTreeMap::new(),
            released_reverse: BTreeMap::new(),
            retired_aliases: BTreeMap::new(),
            alias_reverse: BTreeMap::new(),
            synthetic_window: None,
            next_id: FIRST_MAP_ID,
        }
    }

    /// `id_for_key` returns the stable [`NodeId`] for `key`, reclaiming its released identifier
    /// when available or allocating a fresh identifier while an older one awaits release.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        if let Some(&id) = self.active.get(&key) {
            return id;
        }
        if let Some(id) = self.reclaim_released(&key) {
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
        if let Some(raw) = self.alias_reverse.remove(&id) {
            self.retired_aliases.remove(&raw);
        }
        let key = self.reverse.remove(&id);
        let was_active = key
            .as_ref()
            .is_some_and(|k| self.active.remove(k).is_some());
        if let Some(rel_key) = self.released_reverse.remove(&id) {
            self.released.remove(&rel_key);
        }
        let newly_retired = match self.retired.get_mut(&id) {
            Some(slot) => {
                if slot.is_none() {
                    *slot = key;
                }
                false
            }
            None => {
                self.retired.insert(id, key);
                true
            }
        };
        was_active || newly_retired
    }

    /// `release` marks a previously retired identifier as released by the platform bridge.
    pub fn release(&mut self, id: NodeId) -> bool {
        let Some(key) = self.retired.remove(&id) else {
            return false;
        };
        let Some(k) = key.filter(|_| !self.reverse.contains_key(&id)) else {
            return true;
        };
        if !self.active.contains_key(&k) {
            // Only the newest released id can return through the key, so an older record goes.
            if let Some(older) = self.released.insert(k.clone(), id) {
                self.released_reverse.remove(&older);
            }
            self.released_reverse.insert(id, k);
        } else if self.retired_aliases.get(&id) == self.active.get(&k) {
            // The key lives on this id's alias, so the cached widget holding this id can still
            // return and take the key back. A key already rebuilt under an unrelated id needs no
            // record, which keeps the records bounded.
            self.released_reverse.insert(id, k);
        }
        true
    }

    /// `is_retired` reports whether `id` is currently retired and awaiting bridge release.
    pub fn is_retired(&self, id: NodeId) -> bool {
        self.retired.contains_key(&id)
    }

    /// `pending_release` returns every retired identifier awaiting bridge release, sorted by id.
    pub fn pending_release(&self) -> Vec<NodeId> {
        self.retired.keys().copied().collect()
    }

    pub(crate) fn reserve_existing(&mut self, id: NodeId) {
        if id.0 < DYNAMIC_ID_BASE && id.0 >= self.next_id {
            self.next_id = id.0.saturating_add(1);
        }
    }

    pub(crate) fn resolve_for_build(&mut self, raw: NodeId) -> NodeId {
        // A widget rebuilt through a key that moved onto an alias holds the alias as its own id.
        // It owns that id from now on, so actions on it reach this widget.
        if let Some(cached) = self.alias_reverse.remove(&raw) {
            self.retired_aliases.remove(&cached);
        }
        if let Some(&alias) = self.retired_aliases.get(&raw) {
            return alias;
        }
        if let Some(key) = self.retired.get(&raw).cloned() {
            let fresh = self.allocate_fresh();
            self.retired_aliases.insert(raw, fresh);
            self.alias_reverse.insert(fresh, raw);
            // The key follows its widget onto the alias, so a rebuild through the key keeps the
            // identity the bridge already holds.
            if let Some(key) = key.filter(|k| !self.active.contains_key(k)) {
                self.active.insert(key.clone(), fresh);
                self.reverse.insert(fresh, key);
            }
            return fresh;
        }
        if let Some(key) = self.released_reverse.remove(&raw) {
            if self.released.get(&key) == Some(&raw) {
                self.released.remove(&key);
            }
            if !self.active.contains_key(&key) {
                self.active.insert(key.clone(), raw);
                self.reverse.insert(raw, key);
            }
        }
        raw
    }

    pub(crate) fn resolve_live(&self, id: NodeId) -> NodeId {
        self.retired_aliases.get(&id).copied().unwrap_or(id)
    }

    pub(crate) fn raw_widget_id(&self, live: NodeId) -> NodeId {
        self.alias_reverse.get(&live).copied().unwrap_or(live)
    }

    /// `window_root_id` gives the synthetic window root its id. The id belongs to no key, so an
    /// application key can never turn the window into another node.
    pub(crate) fn window_root_id(&mut self, used: &BTreeSet<NodeId>) -> NodeId {
        if let Some(id) = self.synthetic_window {
            if !used.contains(&id) && !self.retired.contains_key(&id) {
                return id;
            }
        }
        let id = self.allocate_uncolliding(used);
        self.synthetic_window = Some(id);
        id
    }

    fn reclaim_released(&mut self, key: &A11yKey) -> Option<NodeId> {
        let id = self.released.remove(key)?;
        self.released_reverse.remove(&id);
        if self.retired.contains_key(&id) || self.reverse.contains_key(&id) {
            return None;
        }
        self.active.insert(key.clone(), id);
        self.reverse.insert(id, key.clone());
        Some(id)
    }

    fn allocate_uncolliding(&mut self, used: &BTreeSet<NodeId>) -> NodeId {
        loop {
            let candidate = self.allocate_fresh();
            if !used.contains(&candidate) {
                return candidate;
            }
        }
    }

    fn allocate_fresh(&mut self) -> NodeId {
        loop {
            let candidate = NodeId(self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            if !self.is_reserved(candidate) {
                return candidate;
            }
        }
    }

    fn is_reserved(&self, id: NodeId) -> bool {
        self.reverse.contains_key(&id)
            || self.retired.contains_key(&id)
            || self.released_reverse.contains_key(&id)
            || self.alias_reverse.contains_key(&id)
            || self.synthetic_window == Some(id)
    }
}

#[cfg(test)]
#[path = "access_id_tests.rs"]
mod tests;
