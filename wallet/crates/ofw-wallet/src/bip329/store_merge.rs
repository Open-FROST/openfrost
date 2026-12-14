//! This module imports, inserts, and merges validated records into a [`LabelStore`] within its
//! caps.
//!
//! A batch merge does work linear in the batch size. It merges every record first, then settles
//! the freeze flag of each touched outpoint once, then checks the caps once.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use crate::bip329::{
    record_bytes, record_key, stage_jsonl_records, Bip329Record, Bip329Type, RecordKey,
    MAX_BIP329_BYTES, MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::WalletError;

use super::LabelStore;

/// This maps each key that a batch changes to the bytes of its record before the batch.
type BytesBefore = BTreeMap<RecordKey, usize>;

impl LabelStore {
    /// `import_jsonl` atomically validates and merges BIP-329 JSON Lines for the store's network.
    ///
    /// Lines with unknown BIP-329 string `"type"` values are skipped for forward compatibility.
    pub fn import_jsonl(&mut self, jsonl: &str) -> Result<usize, WalletError> {
        if jsonl.len() > MAX_BIP329_BYTES {
            return Err(WalletError::InvalidLabelRecord);
        }
        let staged = stage_jsonl_records(&self.records, jsonl, self.network)?;
        let count = staged.len();
        let mut next = self.clone();
        next.merge_records(staged)?;
        *self = next;
        Ok(count)
    }

    /// Merges already-validated records in order, as if each record arrived alone.
    ///
    /// A later label replaces an earlier label of the same key. The last explicit `spendable`
    /// flag of an outpoint wins. Without one the outpoint keeps the flag that it had. On error the
    /// store can hold part of the batch, so callers merge into a clone.
    pub(crate) fn merge_records(&mut self, records: Vec<Bip329Record>) -> Result<(), WalletError> {
        let mut before = BytesBefore::new();
        let mut flags = BTreeMap::new();
        for rec in records {
            if rec.record_type == Bip329Type::Output {
                let flag = flags.entry(rec.reference.clone()).or_insert(None);
                *flag = rec.spendable.or(*flag);
            }
            self.merge_unchecked(record_key(&rec), rec, &mut before);
        }
        for (reference, explicit) in flags {
            self.settle_flag(&reference, explicit, &mut before);
        }
        self.recount(before)
    }

    fn merge_unchecked(&mut self, key: RecordKey, rec: Bip329Record, before: &mut BytesBefore) {
        note_bytes_before(&self.records, &key, before);
        match rec.label.as_deref() {
            Some(text) if !text.trim().is_empty() => self.recency.touch(&key),
            Some(_) => self.recency.forget(&key),
            None => {}
        }
        match self.records.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(rec);
            }
            Entry::Occupied(mut slot) => {
                let merged = slot.get_mut();
                merged.label = rec.label.or(merged.label.take());
                merged.spendable = rec.spendable.or(merged.spendable);
            }
        }
    }

    /// Gives every record of one outpoint the same flag: the explicit flag, else the old flag.
    fn settle_flag(&mut self, reference: &str, explicit: Option<bool>, before: &mut BytesBefore) {
        let old = || {
            self.matching_records(Bip329Type::Output, reference)
                .find_map(|rec| rec.spendable)
        };
        let Some(flag) = explicit.or_else(old) else {
            return;
        };
        for key in self.matching_keys(Bip329Type::Output, reference) {
            if self
                .records
                .get(&key)
                .is_some_and(|rec| rec.spendable == Some(flag))
            {
                continue;
            }
            note_bytes_before(&self.records, &key, before);
            if let Some(rec) = self.records.get_mut(&key) {
                rec.spendable = Some(flag);
            }
        }
    }

    /// Updates the byte count from the changed keys and checks both store caps.
    fn recount(&mut self, before: BytesBefore) -> Result<(), WalletError> {
        let mut total = self.total_bytes;
        for (key, old_bytes) in before {
            let new_bytes = self.records.get(&key).map_or(0, record_bytes);
            total = total.saturating_sub(old_bytes).saturating_add(new_bytes);
        }
        if self.records.len() > MAX_BIP329_RECORDS {
            return Err(WalletError::InvalidLabelRecord);
        }
        if total > MAX_STORE_BYTES {
            return Err(WalletError::LabelTooLarge);
        }
        self.total_bytes = total;
        Ok(())
    }

    pub(super) fn insert_checked(
        &mut self,
        key: RecordKey,
        rec: Bip329Record,
    ) -> Result<(), WalletError> {
        if self.records.len() >= MAX_BIP329_RECORDS {
            return Err(WalletError::InvalidLabelRecord);
        }
        let next = self.total_bytes.saturating_add(record_bytes(&rec));
        if next > MAX_STORE_BYTES {
            return Err(WalletError::LabelTooLarge);
        }
        self.total_bytes = next;
        self.records.insert(key, rec);
        Ok(())
    }
}

/// Records the bytes of `key` before its first change in a batch. A new key had zero bytes.
fn note_bytes_before(
    records: &crate::bip329::RecordMap,
    key: &RecordKey,
    before: &mut BytesBefore,
) {
    if !before.contains_key(key) {
        before.insert(key.clone(), records.get(key).map_or(0, record_bytes));
    }
}
