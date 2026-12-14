//! This module resolves an id a widget holds to the id its node carries now. An id of a key
//! resolves through the key to the key's one live id. An id without a key gets the toolkit's key
//! when it retires, so it follows the same rule.

use super::{A11yKey, NodeId, NodeIdMap};

impl NodeIdMap {
    /// `resolve_for_build` gives a node built on `raw` its id for this build. The map reserves
    /// `raw`, so it never hands out that number to another node. A retired id of a key, or a
    /// released id the map still knows, resolves to the key's live id. The key gets a live id
    /// first when it has none: a released id takes its key back, and a retired id gets the key a
    /// new one. A retired id without a key of its own has the toolkit's key, so it moves onto one
    /// live id, which every earlier id of its node then resolves to.
    pub(crate) fn resolve_for_build(&mut self, raw: NodeId) -> NodeId {
        self.reserve_existing(raw);
        if let Some(key) = self.retired.get(&raw) {
            return self.id_for_key(key.clone());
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

    /// `bind` makes `id` the live id of `key`.
    pub(super) fn bind(&mut self, key: A11yKey, id: NodeId) {
        self.active.insert(key.clone(), id);
        self.reverse.insert(id, key);
    }

    /// `resolve_live` returns the id a node built on `id` publishes under now. An id of a key
    /// whose key has no live id resolves to itself. It never ties a widget to a node: the build's
    /// records do that.
    pub(crate) fn resolve_live(&self, id: NodeId) -> NodeId {
        let key = self.retired.get(&id).or_else(|| self.released.key_of(id));
        key.and_then(|key| self.active.get(key).copied())
            .unwrap_or(id)
    }

    /// `same_key` reports whether `a` and `b` are ids of one key, live, retired or released. It
    /// holds also while the key has no live id, such as before a returning widget's build.
    pub(crate) fn same_key(&self, a: NodeId, b: NodeId) -> bool {
        let key_of = |id: NodeId| {
            let key = self.reverse.get(&id).or_else(|| self.retired.get(&id));
            key.or_else(|| self.released.key_of(id))
        };
        key_of(a).is_some_and(|key| key_of(b) == Some(key))
    }
}
