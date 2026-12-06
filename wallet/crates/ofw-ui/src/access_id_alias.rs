//! This module moves a retired id onto its alias. A cached widget that still holds a retired id,
//! and a key whose id retired, both land on the same alias, so every holder of the old id reaches
//! the node the key builds now.

use super::{A11yKey, NodeId, NodeIdMap};

impl NodeIdMap {
    /// `resolve_for_build` gives a node built on `raw` its id for this build. The map reserves
    /// `raw`, so it never hands out that number to another node. A retired id moves onto its
    /// alias, and a released id takes its key back.
    pub(crate) fn resolve_for_build(&mut self, raw: NodeId) -> NodeId {
        self.reserve_existing(raw);
        // A widget rebuilt through a key that moved onto an alias holds the alias as its own id.
        // It owns that id from now on, so actions on it reach this widget. A widget that still
        // holds the retired id keeps resolving to the alias, which stays the key's id.
        if self.alias_reverse.contains_key(&raw) {
            self.claimed.insert(raw);
            return raw;
        }
        if self.retired_aliases.contains_key(&raw) || self.retired.contains_key(&raw) {
            return self.alias_retired(raw);
        }
        if let Some(key) = self.released.remove_id(raw) {
            if !self.active.contains_key(&key) {
                self.bind(key, raw);
            }
        }
        raw
    }

    /// `alias_retired` returns the alias of the retired id `raw`, and gives it one when it has
    /// none. The key of `raw` follows onto the alias when the key has no id now, so a rebuild
    /// through the key keeps the identity the bridge already holds.
    pub(super) fn alias_retired(&mut self, raw: NodeId) -> NodeId {
        let alias = match self.retired_aliases.get(&raw) {
            Some(&alias) => alias,
            None => {
                let fresh = self.allocate_fresh();
                self.retired_aliases.insert(raw, fresh);
                self.alias_reverse.insert(fresh, raw);
                fresh
            }
        };
        let key = self.retired.get(&raw).cloned().flatten();
        let free = |map: &NodeIdMap, key: &A11yKey| {
            !map.active.contains_key(key) && !map.reverse.contains_key(&alias)
        };
        if let Some(key) = key.filter(|key| free(self, key)) {
            self.bind(key, alias);
        }
        alias
    }

    /// `bind` makes `id` the current id of `key`.
    fn bind(&mut self, key: A11yKey, id: NodeId) {
        self.active.insert(key.clone(), id);
        self.reverse.insert(id, key);
    }

    /// `resolve_live` returns the id a node built on `id` publishes under now.
    pub(crate) fn resolve_live(&self, id: NodeId) -> NodeId {
        self.retired_aliases.get(&id).copied().unwrap_or(id)
    }

    /// `raw_widget_id` returns the id a widget holds for the node published under `live`. That is
    /// the retired id for an alias, unless a widget built on the alias itself.
    pub(crate) fn raw_widget_id(&self, live: NodeId) -> NodeId {
        if self.claimed.contains(&live) {
            return live;
        }
        self.alias_reverse.get(&live).copied().unwrap_or(live)
    }
}
