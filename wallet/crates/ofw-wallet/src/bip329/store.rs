//! This module stores BIP-329 labels and Sparrow coin-freeze flags in deterministic `BTreeMap` order.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use bitcoin::OutPoint;

use crate::bip329::{
    edit_records_checked, empty_record, parse, record_bytes, record_key, record_to_value,
    stage_jsonl_records, validate_label_text, Bip329Record, Bip329Type, RecordKey, RecordMap,
    MAX_BIP329_BYTES, MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::{WalletError, WalletNetwork};

/// Maximum number of deduplicated recent-label suggestions tracked in memory.
const MAX_RECENT_LABELS: usize = 32;

/// This stores BIP-329 labels and Sparrow coin-freeze flags in deterministic `BTreeMap` order.
///
/// Semantic equality compares stored records only and ignores the transient recent-label cache.
/// Its [`fmt::Debug`] prints only the record count and never exposes labels or references.
#[derive(Clone, Default)]
pub struct LabelStore {
    records: RecordMap,
    total_bytes: usize,
    recent: Vec<String>,
}

impl PartialEq for LabelStore {
    fn eq(&self, other: &Self) -> bool {
        self.records == other.records
    }
}

impl Eq for LabelStore {}

impl fmt::Debug for LabelStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LabelStore")
            .field("count", &self.records.len())
            .finish()
    }
}

impl LabelStore {
    /// `new` creates an empty [`LabelStore`].
    pub fn new() -> Self {
        Self::default()
    }

    /// `len` returns the total number of stored BIP-329 records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// `is_empty` reports whether this store holds zero records.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// `get` looks up a stored record by `(record_type, reference)`, preferring un-origined entries.
    pub fn get(&self, record_type: Bip329Type, reference: &str) -> Option<&Bip329Record> {
        let base = (record_type, reference.to_owned(), None);
        self.records
            .get(&base)
            .or_else(|| self.matching_records(record_type, reference).next())
    }

    /// `label_for` borrows the non-empty label text attached to `(record_type, reference)`.
    pub fn label_for(&self, record_type: Bip329Type, reference: &str) -> Option<&str> {
        self.matching_records(record_type, reference)
            .filter_map(|rec| rec.label.as_deref())
            .find(|text| !text.trim().is_empty())
    }

    /// `records` iterates over all stored records in canonical deterministic order.
    pub fn records(&self) -> impl Iterator<Item = &Bip329Record> {
        self.records.values()
    }

    /// `recent_labels` returns deduplicated recent non-empty labels for UI autocomplete.
    pub fn recent_labels(&self) -> &[String] {
        &self.recent
    }

    /// `set_label` attaches or clears a label for `(record_type, reference)` across matching origins.
    ///
    /// Clearing a label keeps a record only if an `output` spendable flag or `origin` remains set.
    pub fn set_label(
        &mut self,
        record_type: Bip329Type,
        reference: impl Into<String>,
        label: &str,
        expected_net: WalletNetwork,
    ) -> Result<(), WalletError> {
        validate_label_text(label)?;
        let normalized = parse::validate_reference(record_type, &reference.into(), expected_net)?;
        let cleaned = (!label.trim().is_empty()).then(|| label.to_owned());
        let keys = self.matching_keys(record_type, &normalized);
        if !keys.is_empty() {
            let set = |rec: &mut Bip329Record| rec.label.clone_from(&cleaned);
            edit_records_checked(&mut self.records, &mut self.total_bytes, &keys, set)?;
        } else if let Some(text) = cleaned.as_ref() {
            let mut rec = empty_record(record_type, normalized.clone());
            rec.label = Some(text.clone());
            self.insert_checked((record_type, normalized, None), rec)?;
        }
        if let Some(text) = &cleaned {
            self.push_recent(text);
        }
        Ok(())
    }

    /// `set_output_spendable` syncs Sparrow coin freezing with BIP-329 `spendable`.
    ///
    /// Unfreezing preserves an explicit `spendable: true` record so JSONL exports propagate unfreezes.
    pub fn set_output_spendable(
        &mut self,
        outpoint: OutPoint,
        spendable: bool,
    ) -> Result<(), WalletError> {
        let reference = outpoint.to_string();
        if self.sync_output_spendable(&reference, spendable)? {
            return Ok(());
        }
        let mut rec = empty_record(Bip329Type::Output, reference.clone());
        rec.spendable = Some(spendable);
        self.insert_checked((Bip329Type::Output, reference, None), rec)
    }

    /// Sets `spendable` on every origin's record of `reference` within the byte cap.
    ///
    /// Returns whether any record matched. On error nothing changes.
    fn sync_output_spendable(
        &mut self,
        reference: &str,
        spendable: bool,
    ) -> Result<bool, WalletError> {
        let keys = self.matching_keys(Bip329Type::Output, reference);
        let set = |rec: &mut Bip329Record| rec.spendable = Some(spendable);
        edit_records_checked(&mut self.records, &mut self.total_bytes, &keys, set)?;
        Ok(!keys.is_empty())
    }

    /// `is_output_frozen` reports whether `outpoint` is marked `spendable: false`.
    pub fn is_output_frozen(&self, outpoint: OutPoint) -> bool {
        self.matching_records(Bip329Type::Output, &outpoint.to_string())
            .any(|rec| rec.spendable == Some(false))
    }

    /// `frozen_outpoints` collects all outpoints marked `spendable: false`.
    pub fn frozen_outpoints(&self) -> BTreeSet<OutPoint> {
        self.records
            .values()
            .filter(|rec| rec.record_type == Bip329Type::Output && rec.spendable == Some(false))
            .filter_map(|rec| OutPoint::from_str(&rec.reference).ok())
            .collect()
    }

    /// `import_jsonl` atomically validates and merges BIP-329 JSON Lines for `expected_net`.
    ///
    /// Lines with unknown BIP-329 string `"type"` values are skipped for forward compatibility.
    pub fn import_jsonl(
        &mut self,
        jsonl: &str,
        expected_net: WalletNetwork,
    ) -> Result<usize, WalletError> {
        if jsonl.len() > MAX_BIP329_BYTES {
            return Err(WalletError::InvalidLabelRecord);
        }
        let staged = stage_jsonl_records(&self.records, jsonl, expected_net)?;
        let count = staged.len();
        let mut next = self.clone();
        for record in staged {
            next.upsert_record(record)?;
        }
        *self = next;
        Ok(count)
    }

    /// `export_jsonl` formats all stored records as deterministic compact BIP-329 JSON Lines.
    pub fn export_jsonl(&self) -> String {
        self.records
            .values()
            .map(|record| record_to_value(record).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Inserts or merges one already-validated BIP-329 record while keeping output freeze state
    /// synchronized across origins and enforcing cumulative byte bounds.
    ///
    /// On error the store can hold part of the change, so callers stage the store on a clone.
    pub(crate) fn upsert_record(&mut self, mut record: Bip329Record) -> Result<(), WalletError> {
        let key = record_key(&record);
        if record.record_type == Bip329Type::Output && record.spendable.is_none() {
            // A record that joins a frozen or unfrozen outpoint takes its flag, so the records of
            // one outpoint always agree and an export re-imports to the same bytes.
            record.spendable = self
                .matching_records(Bip329Type::Output, &record.reference)
                .find_map(|rec| rec.spendable);
        }
        let spendable = record.spendable;
        let ref_copy = record.reference.clone();
        if let Some(text) = record.label.as_deref().filter(|s| !s.trim().is_empty()) {
            self.push_recent(text);
        }
        self.merge_record_checked(key, record)?;
        if let Some(sp) = spendable {
            self.sync_output_spendable(&ref_copy, sp)?;
        }
        Ok(())
    }

    fn merge_record_checked(
        &mut self,
        key: RecordKey,
        rec: Bip329Record,
    ) -> Result<(), WalletError> {
        let Some(existing) = self.records.get(&key) else {
            return self.insert_checked(key, rec);
        };
        let mut merged = existing.clone();
        merged.label = rec.label.or(merged.label);
        merged.spendable = rec.spendable.or(merged.spendable);
        let next = self
            .total_bytes
            .saturating_sub(record_bytes(existing))
            .saturating_add(record_bytes(&merged));
        if next > MAX_STORE_BYTES {
            return Err(WalletError::LabelTooLarge);
        }
        self.total_bytes = next;
        self.records.insert(key, merged);
        Ok(())
    }

    fn insert_checked(&mut self, key: RecordKey, rec: Bip329Record) -> Result<(), WalletError> {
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

    fn matching_keys(&self, record_type: Bip329Type, reference: &str) -> Vec<RecordKey> {
        let target = reference.to_owned();
        let start = (record_type, target.clone(), None);
        self.records
            .range(start..)
            .take_while(move |((k, r, _), _)| *k == record_type && *r == target)
            .map(|(k, _)| k.clone())
            .collect()
    }

    fn matching_records(
        &self,
        record_type: Bip329Type,
        reference: &str,
    ) -> impl Iterator<Item = &Bip329Record> {
        let target = reference.to_owned();
        let start = (record_type, target.clone(), None);
        self.records
            .range(start..)
            .take_while(move |((k, r, _), _)| *k == record_type && *r == target)
            .map(|(_, rec)| rec)
    }

    fn push_recent(&mut self, label: &str) {
        self.recent.retain(|existing| existing != label);
        self.recent.insert(0, label.to_owned());
        self.recent.truncate(MAX_RECENT_LABELS);
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
