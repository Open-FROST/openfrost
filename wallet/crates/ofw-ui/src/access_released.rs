//! Bounded cache of recently released accessibility identifiers for [`super::NodeIdMap`].

use std::collections::BTreeMap;

use super::{A11yKey, NodeId};

/// Maximum number of released accessibility key records retained for identifier reclamation.
pub(super) const MAX_RELEASED_RECORDS: usize = 4096;

#[derive(Clone, Debug, Default)]
pub(super) struct ReleasedCache {
    by_key: BTreeMap<A11yKey, NodeId>,
    by_id: BTreeMap<NodeId, (A11yKey, u64)>,
    by_seq: BTreeMap<u64, NodeId>,
    next_seq: u64,
}

impl ReleasedCache {
    pub(super) fn insert_key_and_id(&mut self, key: A11yKey, id: NodeId) {
        let _ = self.remove_id(id);
        if let Some(older) = self.by_key.insert(key.clone(), id) {
            self.remove_id_only(older);
        }
        self.insert_id_entry(id, key);
        self.evict_oldest();
    }

    pub(super) fn insert_id_only(&mut self, id: NodeId, key: A11yKey) {
        let _ = self.remove_id(id);
        self.insert_id_entry(id, key);
        self.evict_oldest();
    }

    pub(super) fn remove_id(&mut self, id: NodeId) -> Option<A11yKey> {
        let (key, seq) = self.by_id.remove(&id)?;
        self.by_seq.remove(&seq);
        if self.by_key.get(&key) == Some(&id) {
            self.by_key.remove(&key);
        }
        Some(key)
    }

    pub(super) fn remove_key(&mut self, key: &A11yKey) -> Option<NodeId> {
        let id = self.by_key.remove(key)?;
        self.remove_id_only(id);
        Some(id)
    }

    pub(super) fn contains_id(&self, id: NodeId) -> bool {
        self.by_id.contains_key(&id)
    }

    fn insert_id_entry(&mut self, id: NodeId, key: A11yKey) {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.by_id.insert(id, (key, seq));
        self.by_seq.insert(seq, id);
    }

    fn remove_id_only(&mut self, id: NodeId) {
        if let Some((_, seq)) = self.by_id.remove(&id) {
            self.by_seq.remove(&seq);
        }
    }

    fn evict_oldest(&mut self) {
        while self.by_id.len() > MAX_RELEASED_RECORDS {
            let Some((&oldest_seq, &oldest_id)) = self.by_seq.first_key_value() else {
                break;
            };
            self.by_seq.remove(&oldest_seq);
            if let Some((key, _)) = self.by_id.remove(&oldest_id) {
                if self.by_key.get(&key) == Some(&oldest_id) {
                    self.by_key.remove(&key);
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        (self.by_key.len(), self.by_id.len(), self.by_seq.len())
    }
}
