//! Bounded cache of recently released accessibility identifiers for [`super::NodeIdMap`].

use std::collections::BTreeMap;

use super::{A11yKey, NodeId};

/// Maximum number of released model-key records retained for identifier reclamation.
pub(super) const MAX_RELEASED_RECORDS: usize = 4096;

#[derive(Clone, Debug)]
struct Record {
    key: A11yKey,
    /// This eviction position exists only for keys rooted in [`A11yKey::Model`].
    seq: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ReleasedCache {
    by_key: BTreeMap<A11yKey, NodeId>,
    holders: BTreeMap<A11yKey, NodeId>,
    by_id: BTreeMap<NodeId, Record>,
    by_seq: BTreeMap<u64, NodeId>,
    next_seq: u64,
}

impl ReleasedCache {
    pub(super) fn insert_key_and_id(&mut self, key: A11yKey, id: NodeId) {
        let _ = self.remove_id(id);
        if let Some(older) = self.by_key.insert(key.clone(), id) {
            let _ = self.remove_id(older);
        }
        self.insert_id_entry(id, key);
    }

    pub(super) fn insert_id_only(&mut self, id: NodeId, key: A11yKey) {
        let _ = self.remove_id(id);
        // A key moves onto the alias of each id it retires, so every generation leaves a holder.
        // Only the newest cached holder of a key stays, which keeps one record per key.
        if let Some(older) = self.holders.insert(key.clone(), id) {
            let _ = self.remove_id(older);
        }
        self.insert_id_entry(id, key);
    }

    pub(super) fn remove_id(&mut self, id: NodeId) -> Option<A11yKey> {
        let record = self.by_id.remove(&id)?;
        if let Some(seq) = record.seq {
            self.by_seq.remove(&seq);
        }
        for index in [&mut self.by_key, &mut self.holders] {
            if index.get(&record.key) == Some(&id) {
                index.remove(&record.key);
            }
        }
        Some(record.key)
    }

    /// `take_for_rebuild` hands out the key's released id for a rebuild through the key. The key
    /// also drops its holder record, so an older cached widget can no longer take the key back.
    pub(super) fn take_for_rebuild(&mut self, key: &A11yKey) -> Option<NodeId> {
        if let Some(holder) = self.holders.remove(key) {
            let _ = self.remove_id(holder);
        }
        let id = self.by_key.remove(key)?;
        let _ = self.remove_id(id);
        Some(id)
    }

    pub(super) fn contains_id(&self, id: NodeId) -> bool {
        self.by_id.contains_key(&id)
    }

    fn insert_id_entry(&mut self, id: NodeId, key: A11yKey) {
        // Widget keys come from a fixed set of names in code, so only model records need the cap.
        let seq = is_model_rooted(&key).then(|| {
            let seq = self.next_seq;
            self.next_seq = self.next_seq.saturating_add(1);
            self.by_seq.insert(seq, id);
            seq
        });
        self.by_id.insert(id, Record { key, seq });
        while self.by_seq.len() > MAX_RELEASED_RECORDS {
            let Some((_, oldest)) = self.by_seq.pop_first() else {
                break;
            };
            let _ = self.remove_id(oldest);
        }
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        (self.by_key.len(), self.by_id.len(), self.by_seq.len())
    }
}

/// `is_model_rooted` reports whether `key` or the root parent of its parts is a model key.
fn is_model_rooted(key: &A11yKey) -> bool {
    let mut root = key;
    while let A11yKey::Part { parent, .. } = root {
        root = parent;
    }
    matches!(root, A11yKey::Model { .. })
}
