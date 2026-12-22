//! This module imports, inserts, and merges validated records into a [`LabelStore`] within its
//! caps.
//!
//! A batch merge merges every record first, then settles the freeze flag of each touched outpoint
//! once, then checks the caps once. It serializes each changed record at most twice. Settling also
//! visits every record of a touched outpoint. `import_jsonl` merges into a copy of the whole store,
//! so its time and memory also grow with the store.

use std::collections::BTreeMap;

use crate::bip329::{
    is_empty_record, parse, record_bytes, record_key, Bip329Record, Bip329Type, RecordKey,
    MAX_BIP329_BYTES, MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::WalletError;

use super::LabelStore;

/// This maps each key that a batch changes to the bytes of its record before the batch.
type BytesBefore = BTreeMap<RecordKey, usize>;

/// This maps each outpoint that a batch touches to its flag at the current point of the batch.
type OutpointFlags = BTreeMap<String, Option<bool>>;

impl LabelStore {
    /// `import_jsonl` atomically validates and merges BIP-329 JSON Lines for the store's network.
    ///
    /// Lines with unknown BIP-329 string `"type"` values are skipped for forward compatibility. A
    /// label that is blank after the fold clears the stored labels in the same way as
    /// [`Self::set_label`]. A line without a label keeps the stored label. The record and byte caps
    /// apply to the store after the merge, so an import that clears records fits a full store.
    /// The result is the number of records of known types that the import read, also records that
    /// the store doesn't keep.
    pub fn import_jsonl(&mut self, jsonl: &str) -> Result<usize, WalletError> {
        if jsonl.len() > MAX_BIP329_BYTES {
            return Err(WalletError::InvalidLabelRecord);
        }
        let staged = parse::parse_jsonl(jsonl, self.network)?;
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
            let flag = self.track_flag(&rec, &mut flags);
            self.merge_unchecked(record_key(&rec), rec, flag, &mut before);
        }
        for (reference, flag) in flags {
            if let Some(flag) = flag {
                self.settle_flag(&reference, flag, &mut before);
            }
        }
        self.recount(before)
    }

    /// Returns the flag that the outpoint of `rec` has at this point of the batch.
    ///
    /// That flag is the last explicit flag of the batch so far, else the flag from before the
    /// batch. A record of another type has no flag.
    fn track_flag(&self, rec: &Bip329Record, flags: &mut OutpointFlags) -> Option<bool> {
        if rec.record_type != Bip329Type::Output {
            return None;
        }
        let flag = flags.entry(rec.reference.clone()).or_insert_with(|| {
            self.matching_records(Bip329Type::Output, &rec.reference)
                .find_map(|old| old.spendable)
        });
        *flag = rec.spendable.or(*flag);
        *flag
    }

    /// Merges one record as if it arrived alone. `flag` is the flag of its outpoint at this point.
    ///
    /// A blank label clears the stored labels like [`LabelStore::set_label`]. A line with no label
    /// and no flag creates no record. A stored record stays while it has a label or its outpoint
    /// has a flag.
    fn merge_unchecked(
        &mut self,
        key: RecordKey,
        mut rec: Bip329Record,
        flag: Option<bool>,
        before: &mut BytesBefore,
    ) {
        if rec
            .label
            .as_deref()
            .is_some_and(|text| text.trim().is_empty())
        {
            rec.label = None;
            self.clear_in_batch(&key, flag, before);
        }
        if is_empty_record(&rec) && !self.records.contains_key(&key) {
            return;
        }
        note_bytes_before(&self.records, &key, before);
        if rec.label.is_some() {
            self.recency.touch(&key);
        }
        let merged = merged_over(self.records.remove(&key), rec);
        if is_kept(&merged, flag) {
            self.records.insert(key, merged);
        }
    }

    /// Clears the label of the record at `key` and of its origin-free record inside a batch.
    ///
    /// A record that then has no label and no flag goes away, as in [`LabelStore::set_label`].
    fn clear_in_batch(&mut self, key: &RecordKey, flag: Option<bool>, before: &mut BytesBefore) {
        let shared = (key.0, key.1.clone(), None);
        let targets = if key.2.is_some() {
            vec![shared, key.clone()]
        } else {
            vec![shared]
        };
        for target in targets {
            if self
                .records
                .get(&target)
                .is_none_or(|rec| rec.label.is_none())
            {
                continue;
            }
            note_bytes_before(&self.records, &target, before);
            self.recency.forget(&target);
            if let Some(rec) = self.records.get_mut(&target) {
                rec.label = None;
                if !is_kept(rec, flag) {
                    self.records.remove(&target);
                }
            }
        }
    }

    /// Gives every record of one outpoint the flag that the batch settled on.
    fn settle_flag(&mut self, reference: &str, flag: bool, before: &mut BytesBefore) {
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

/// Returns `rec` merged over the stored record `old`. A label or a flag of `rec` replaces the
/// stored value, and an absent value keeps the stored value.
fn merged_over(old: Option<Bip329Record>, rec: Bip329Record) -> Bip329Record {
    match old {
        Some(old) => Bip329Record {
            label: rec.label.or(old.label),
            spendable: rec.spendable.or(old.spendable),
            ..old
        },
        None => rec,
    }
}

/// Reports whether the store keeps `rec`, whose outpoint has `flag` at this point of a batch.
///
/// The settle step gives each stored output record the flag of its outpoint, so that flag keeps a
/// stored record. The flag never creates a record for a line with no label and no flag.
fn is_kept(rec: &Bip329Record, flag: Option<bool>) -> bool {
    !is_empty_record(rec) || flag.is_some()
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

impl LabelStore {
    /// The store counts a final newline that the canonical export omits.
    pub(crate) fn export_len(&self) -> usize {
        self.total_bytes.saturating_sub(1)
    }
}
