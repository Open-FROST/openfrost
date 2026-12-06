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

/// `ReleasedCache` keeps the released ids of each key, so a widget that holds one still reaches
/// the key. A key takes back a released id before it gets a fresh one, so the ids of a key stay
/// as few as the ids it held at once.
#[derive(Clone, Debug, Default)]
pub(super) struct ReleasedCache {
    /// This map holds the newest id each key released while it had no live id.
    by_key: BTreeMap<A11yKey, NodeId>,
    /// This map holds every other released id of each key, oldest first.
    holders: BTreeMap<A11yKey, Vec<NodeId>>,
    by_id: BTreeMap<NodeId, Record>,
    by_seq: BTreeMap<u64, NodeId>,
    next_seq: u64,
}

impl ReleasedCache {
    /// `insert_free` records `id`, which `key` released while it had no live id. A rebuild
    /// through the key takes it first. The key's older such id stays as a holder.
    pub(super) fn insert_free(&mut self, key: A11yKey, id: NodeId) {
        let _ = self.remove_id(id);
        if let Some(older) = self.by_key.insert(key.clone(), id) {
            self.holders.entry(key.clone()).or_default().push(older);
        }
        self.insert_id_entry(id, key);
    }

    /// `insert_held` records `id`, which `key` released while it lived on another id.
    pub(super) fn insert_held(&mut self, id: NodeId, key: A11yKey) {
        let _ = self.remove_id(id);
        self.holders.entry(key.clone()).or_default().push(id);
        self.insert_id_entry(id, key);
    }

    pub(super) fn remove_id(&mut self, id: NodeId) -> Option<A11yKey> {
        let record = self.by_id.remove(&id)?;
        if let Some(seq) = record.seq {
            self.by_seq.remove(&seq);
        }
        if self.by_key.get(&record.key) == Some(&id) {
            self.by_key.remove(&record.key);
        }
        if let Some(held) = self.holders.get_mut(&record.key) {
            held.retain(|&h| h != id);
            if held.is_empty() {
                self.holders.remove(&record.key);
            }
        }
        Some(record.key)
    }

    /// `take_for_rebuild` hands out a released id of `key` for a rebuild through the key: the
    /// newest free one, or else the newest holder. The key's other records stay.
    pub(super) fn take_for_rebuild(&mut self, key: &A11yKey) -> Option<NodeId> {
        let id = match self.by_key.get(key) {
            Some(&id) => id,
            None => *self.holders.get(key)?.last()?,
        };
        let _ = self.remove_id(id);
        Some(id)
    }

    /// `key_of` returns the key of the released id `id`, while the cache keeps its record.
    pub(super) fn key_of(&self, id: NodeId) -> Option<&A11yKey> {
        self.by_id.get(&id).map(|record| &record.key)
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
