//! This module resolves an id a widget holds to the id its node carries now. An id of a key
//! resolves through the key to the key's one live id. An id without a key that retired moves onto
//! its own alias.

use super::{A11yKey, NodeId, NodeIdMap};

impl NodeIdMap {
    /// `resolve_for_build` gives a node built on `raw` its id for this build. The map reserves
    /// `raw`, so it never hands out that number to another node. A retired id of a key, or a
    /// released id the map still knows, resolves to the key's live id. The key gets a live id
    /// first when it has none: a released id takes its key back, and a retired id gets the key a
    /// new one. A retired id without a key moves onto its alias.
    pub(crate) fn resolve_for_build(&mut self, raw: NodeId) -> NodeId {
        self.reserve_existing(raw);
        if let Some(Some(key)) = self.retired.get(&raw) {
            return self.id_for_key(key.clone());
        }
        if self.retired.contains_key(&raw) || self.retired_aliases.contains_key(&raw) {
            return self.alias_retired(raw);
        }
        if let Some(key) = self.released.key_of(raw).cloned() {
            if !self.active.contains_key(&key) {
                let _ = self.released.remove_id(raw);
                self.bind(key.clone(), raw);
            }
            return self.id_for_key(key);
        }
        raw
    }

    /// `alias_retired` returns the alias of the retired id `raw`, which has no key, and gives it
    /// one when it has none.
    fn alias_retired(&mut self, raw: NodeId) -> NodeId {
        if let Some(&alias) = self.retired_aliases.get(&raw) {
            return alias;
        }
        let fresh = self.allocate_fresh();
        self.retired_aliases.insert(raw, fresh);
        self.alias_reverse.insert(fresh, raw);
        fresh
    }

    /// `bind` makes `id` the live id of `key`.
    pub(super) fn bind(&mut self, key: A11yKey, id: NodeId) {
        self.active.insert(key.clone(), id);
        self.reverse.insert(id, key);
    }

    /// `resolve_live` returns the id a node built on `id` publishes under now. A widget matches a
    /// node when this gives the node's id for the widget's own id. An id of a key whose key has
    /// no live id resolves to itself.
    pub(crate) fn resolve_live(&self, id: NodeId) -> NodeId {
        let key = match self.retired.get(&id) {
            Some(key) => key.as_ref(),
            None => self.released.key_of(id),
        };
        match key {
            Some(key) => self.active.get(key).copied().unwrap_or(id),
            None => self.retired_aliases.get(&id).copied().unwrap_or(id),
        }
    }
}
