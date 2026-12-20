//! This module allocates persistent accessibility node identifiers and manages delayed
//! retirement until platform bridges release destroyed elements.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "access_id_alias.rs"]
mod alias;
#[path = "access_released.rs"]
mod released;

use self::released::ReleasedCache;

/// Dynamic widget identifiers start at bit 48 so they never collide with per-map persistent IDs.
const DYNAMIC_ID_BASE: u64 = 1 << 48;
/// Persistent map identifiers start at one so zero is never a valid node identifier.
const FIRST_MAP_ID: u64 = 1;
/// This kind names the toolkit's model key of each id that retires without a key of its own.
const KEYLESS_KIND: &str = "ofw-ui:keyless";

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
        // Bit 63 sits above both persistent map ids and dynamic ids. Derived stops therefore never
        // collide with either.
        NodeId(self.0 | (1 << 63))
    }
}

/// `A11yKey` is a persistent widget or wallet-model key that maps onto a stable [`NodeId`].
///
/// Kinds and names that start with `ofw-ui:` belong to the toolkit, and no application key uses
/// that prefix.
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
    ///
    /// Widget keys come from a fixed set of names in code, and their released records never
    /// expire. A key built from data, such as one per record, uses [`A11yKey::model`].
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
    /// This map holds the one live id of each key that has one.
    active: BTreeMap<A11yKey, NodeId>,
    reverse: BTreeMap<NodeId, A11yKey>,
    /// This map holds every retired id that awaits release, with its key. An id that retires
    /// without a key gets the toolkit's key for it, so it follows the rule of keys.
    retired: BTreeMap<NodeId, A11yKey>,
    released: ReleasedCache,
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
            released: ReleasedCache::default(),
            synthetic_window: None,
            next_id: FIRST_MAP_ID,
        }
    }

    /// `id_for_key` returns the live [`NodeId`] of `key`. A key has at most one live id at a time.
    /// A key without one takes back its newest released id, or else a fresh id. Every retired id
    /// of the key, and each released id the map still knows, then resolves to that id. A widget
    /// that holds an older id of the key therefore reaches the node the key builds now.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        if let Some(&id) = self.active.get(&key) {
            return id;
        }
        let id = match self.reclaim_released(&key) {
            Some(id) => id,
            None => self.allocate_fresh(),
        };
        self.bind(key, id);
        id
    }

    /// `lookup` returns the active [`NodeId`] mapped to `key`, if present.
    pub fn lookup(&self, key: &A11yKey) -> Option<NodeId> {
        self.active.get(key).copied()
    }

    /// `retire` removes an active identifier and reserves that number until [`NodeIdMap::release`]
    /// confirms bridge cleanup. A key's live id joins the key's retired ids, and nothing resolves
    /// to it any more. The key's next demand gives it a new live id. An id without a key gets the
    /// toolkit's model key for it, so the id and each later id of its node follow one key.
    pub fn retire(&mut self, id: NodeId) -> bool {
        let key = self.reverse.remove(&id);
        let was_active = key
            .as_ref()
            .is_some_and(|k| self.active.remove(k).is_some());
        let _ = self.released.remove_id(id);
        let key = key.unwrap_or_else(|| keyless(id));
        let newly_retired = !self.retired.contains_key(&id);
        let _ = self.retired.entry(id).or_insert(key);
        was_active || newly_retired
    }

    /// `release` marks a previously retired identifier as released by the platform bridge. The id
    /// leaves its key's retired ids. The map keeps a record of the key's released id, so a cached
    /// widget that holds it still reaches the key, and the key can take it back.
    pub fn release(&mut self, id: NodeId) -> bool {
        let Some(key) = self.retired.remove(&id) else {
            return false;
        };
        if self.reverse.contains_key(&id) {
            return true;
        }
        if self.active.contains_key(&key) {
            self.released.insert_held(id, key);
        } else {
            self.released.insert_free(key, id);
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
        let id = self.released.take_for_rebuild(key)?;
        let taken = self.retired.contains_key(&id) || self.reverse.contains_key(&id);
        (!taken).then_some(id)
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
            || self.released.contains_id(id)
            || self.synthetic_window == Some(id)
    }
}

/// `keyless` gives the toolkit's model key of `id`, an id that retired without a key.
fn keyless(id: NodeId) -> A11yKey {
    A11yKey::model(KEYLESS_KIND, id.raw())
}

#[cfg(test)]
#[path = "access_id_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "access_id_keyless_tests.rs"]
mod keyless_tests;

#[cfg(test)]
#[path = "access_id_menu_tests.rs"]
mod menu_tests;
