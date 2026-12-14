//! This module orders the labeled records of a [`LabelStore`] by their last label write, so the
//! store can suggest recent labels for each origin.
//!
//! The order holds only records that carry a label now, one entry for each record. Every origin
//! therefore keeps all its labels, and no other origin can push them out. The store caps also
//! bound the order. A wallet gets suggestions only from its own origin and from records without
//! an origin, as in [`LabelStore::label_for`].

use std::collections::{BTreeMap, BTreeSet};
use std::iter::Peekable;

use crate::bip329::{parse, RecordKey};

use super::LabelStore;

/// Most suggestions that [`LabelStore::recent_labels`] returns.
const MAX_RECENT_LABELS: usize = 32;

/// This orders labeled records by the time of their last label write.
#[derive(Clone, Default)]
pub(super) struct Recency {
    /// Each label write takes the next value of this counter.
    clock: u64,
    /// This maps each labeled record to the time of its last label write.
    written: BTreeMap<RecordKey, u64>,
    /// This orders labeled records by origin and then by write time.
    by_origin: BTreeMap<(Option<String>, u64), RecordKey>,
}

impl Recency {
    /// Notes a label write to the record at `key`.
    pub(super) fn touch(&mut self, key: &RecordKey) {
        self.forget(key);
        self.clock += 1;
        self.written.insert(key.clone(), self.clock);
        self.by_origin
            .insert((key.2.clone(), self.clock), key.clone());
    }

    /// Drops the record at `key` after its label was cleared.
    pub(super) fn forget(&mut self, key: &RecordKey) {
        if let Some(time) = self.written.remove(key) {
            self.by_origin.remove(&(key.2.clone(), time));
        }
    }

    /// Returns the write times and keys of the labeled records of `origin`, newest first.
    fn newest(&self, origin: Option<String>) -> impl Iterator<Item = (u64, &RecordKey)> {
        let range = (origin.clone(), 0)..=(origin, u64::MAX);
        self.by_origin
            .range(range)
            .rev()
            .map(|((_, time), key)| (*time, key))
    }
}

impl LabelStore {
    /// `recent_labels` returns up to 32 distinct labels for the wallet with `origin`, newest label
    /// write first, for UI autocomplete.
    ///
    /// It returns labels that records with exactly that origin or with no origin hold now. A
    /// cleared label therefore leaves the suggestions. An origin that fails to parse matches only
    /// records without an origin.
    pub fn recent_labels(&self, origin: Option<&str>) -> Vec<&str> {
        let own = origin.and_then(|text| parse::parse_origin(text).ok());
        let own_records = own.into_iter().flat_map(|o| self.recency.newest(Some(o)));
        let shared_records = self.recency.newest(None);
        let mut seen = BTreeSet::new();
        merge_newest(own_records.peekable(), shared_records.peekable())
            .filter_map(|key| self.records.get(key)?.label.as_deref())
            .filter(|label| !label.trim().is_empty() && seen.insert(*label))
            .take(MAX_RECENT_LABELS)
            .collect()
    }
}

/// Merges two newest-first streams of labeled records into one newest-first stream of keys.
fn merge_newest<'a>(
    mut first: Peekable<impl Iterator<Item = (u64, &'a RecordKey)>>,
    mut second: Peekable<impl Iterator<Item = (u64, &'a RecordKey)>>,
) -> impl Iterator<Item = &'a RecordKey> {
    std::iter::from_fn(move || {
        let from_first = match (first.peek(), second.peek()) {
            (Some(a), Some(b)) => a.0 >= b.0,
            (found, _) => found.is_some(),
        };
        let next = if from_first {
            first.next()
        } else {
            second.next()
        };
        next.map(|(_, key)| key)
    })
}
