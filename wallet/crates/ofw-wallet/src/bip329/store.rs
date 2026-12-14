//! This module stores BIP-329 labels and Sparrow coin-freeze flags in deterministic `BTreeMap` order.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use bitcoin::OutPoint;

use crate::bip329::origin::normalize_origin;
use crate::bip329::{
    edit_records_checked, empty_record, parse, record_to_value, stage_jsonl_records,
    validate_label_text, Bip329Record, Bip329Type, RecordKey, RecordMap, MAX_BIP329_BYTES,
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

    /// `get` looks up the record of `(record_type, reference)` with exactly `origin`.
    ///
    /// `origin` matches in any spelling that normalizes to the stored spelling.
    pub fn get(
        &self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
    ) -> Option<&Bip329Record> {
        let origin = match origin {
            Some(text) => Some(normalize_origin(text).ok()?),
            None => None,
        };
        self.records
            .get(&(record_type, reference.to_owned(), origin))
    }

    /// `label_for` returns the non-blank label of `(record_type, reference)` for the wallet with
    /// the BIP-329 `origin`.
    ///
    /// The record with that origin comes first, and a record without an origin is the fallback. A
    /// record of another origin never matches, so one account never shows another account's
    /// label. Pass [`crate::WalletDescriptor::abbreviated_origin`] as `origin`.
    pub fn label_for(
        &self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
    ) -> Option<&str> {
        let own = origin.and_then(|_| self.get(record_type, reference, origin));
        let shared = self.get(record_type, reference, None);
        [own, shared]
            .into_iter()
            .flatten()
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

    /// `set_label` sets or clears the label of `(record_type, reference)` for the wallet with
    /// the BIP-329 `origin`.
    ///
    /// A label goes into the record with that origin, so other accounts keep their own labels.
    /// Clearing also clears the origin-free record, so [`Self::label_for`] can't bring a cleared
    /// label back through its fallback. A cleared record stays only while it keeps an `origin` or
    /// a `spendable` flag.
    pub fn set_label(
        &mut self,
        record_type: Bip329Type,
        reference: impl Into<String>,
        origin: Option<&str>,
        label: &str,
        expected_net: WalletNetwork,
    ) -> Result<(), WalletError> {
        validate_label_text(label)?;
        let normalized = parse::validate_reference(record_type, &reference.into(), expected_net)?;
        let origin = origin.map(parse::parse_origin).transpose()?;
        let own = (record_type, normalized, origin);
        if label.trim().is_empty() {
            self.clear_label(own)
        } else {
            self.write_label(own, label)
        }
    }

    /// Writes `text` into the record at `key` and creates that record when it's missing.
    fn write_label(&mut self, key: RecordKey, text: &str) -> Result<(), WalletError> {
        if self.records.contains_key(&key) {
            let set = |rec: &mut Bip329Record| rec.label = Some(text.to_owned());
            edit_records_checked(&mut self.records, &mut self.total_bytes, &[key], set)?;
        } else {
            let mut rec = empty_record(key.0, key.1.clone());
            rec.origin.clone_from(&key.2);
            rec.spendable = self.inherited_spendable(key.0, &key.1);
            rec.label = Some(text.to_owned());
            self.insert_checked(key, rec)?;
        }
        self.push_recent(text);
        Ok(())
    }

    /// Clears the label of the record at `key` and of its origin-free record.
    fn clear_label(&mut self, key: RecordKey) -> Result<(), WalletError> {
        let mut keys = vec![(key.0, key.1.clone(), None)];
        if key.2.is_some() {
            keys.push(key);
        }
        keys.retain(|key| self.records.contains_key(key));
        let clear = |rec: &mut Bip329Record| rec.label = None;
        edit_records_checked(&mut self.records, &mut self.total_bytes, &keys, clear)
    }

    /// Returns the `spendable` flag that a new record of `reference` takes from its outpoint.
    ///
    /// The records of one outpoint always agree, so an export re-imports to the same bytes.
    fn inherited_spendable(&self, record_type: Bip329Type, reference: &str) -> Option<bool> {
        if record_type != Bip329Type::Output {
            return None;
        }
        self.matching_records(Bip329Type::Output, reference)
            .find_map(|rec| rec.spendable)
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

#[path = "store_merge.rs"]
mod merge;

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
