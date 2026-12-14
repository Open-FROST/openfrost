//! This module stores BIP-329 labels and Sparrow coin-freeze flags in deterministic `BTreeMap` order.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use bitcoin::OutPoint;

use crate::bip329::{
    edit_records_checked, empty_record, normalize_label, parse, record_to_value, Bip329Record,
    Bip329Type, RecordKey, RecordMap,
};
use crate::{WalletError, WalletNetwork};

use recent::Recency;

/// This stores BIP-329 labels and Sparrow coin-freeze flags in deterministic `BTreeMap` order.
///
/// A store belongs to one network for life. Every address and extended key reference uses that
/// network, so an export always re-imports into a store of the same network. Semantic equality
/// compares the network and the stored records and ignores the transient label-write order. Its
/// [`fmt::Debug`] prints only the network and the record count and never exposes labels or
/// references.
#[derive(Clone)]
pub struct LabelStore {
    network: WalletNetwork,
    records: RecordMap,
    total_bytes: usize,
    recency: Recency,
}

impl PartialEq for LabelStore {
    fn eq(&self, other: &Self) -> bool {
        self.network == other.network && self.records == other.records
    }
}

impl Eq for LabelStore {}

impl fmt::Debug for LabelStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LabelStore")
            .field("network", &self.network)
            .field("count", &self.records.len())
            .finish()
    }
}

impl LabelStore {
    /// `new` creates an empty [`LabelStore`] for `network`.
    pub fn new(network: WalletNetwork) -> Self {
        Self {
            network,
            records: RecordMap::new(),
            total_bytes: 0,
            recency: Recency::default(),
        }
    }

    /// `network` returns the network of every reference in this store.
    pub const fn network(&self) -> WalletNetwork {
        self.network
    }

    /// `len` returns the total number of stored BIP-329 records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// `is_empty` reports whether this store holds zero records.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// `get` returns the record of `(record_type, reference)` with exactly `origin`, with no
    /// fallback.
    ///
    /// The reference and the origin match in any spelling that [`Self::set_label`] accepts for
    /// the same record.
    pub fn get(
        &self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
    ) -> Option<&Bip329Record> {
        let key = self.canonical_key(record_type, reference, origin).ok()?;
        self.records.get(&key)
    }

    /// Normalizes a reference and an origin into the key that reads and writes share.
    ///
    /// Each field passes its length cap before the parser copies or decodes the field.
    fn canonical_key(
        &self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
    ) -> Result<RecordKey, WalletError> {
        let reference = parse::validate_reference(record_type, reference, self.network)?;
        let origin = origin.map(parse::parse_origin).transpose()?;
        Ok((record_type, reference, origin))
    }

    /// `label_for` returns the non-blank label of `(record_type, reference)` for the wallet with
    /// the BIP-329 `origin`.
    ///
    /// The record with that origin comes first, and a record without an origin is the fallback. A
    /// record of another origin never matches, so one account never shows another account's
    /// label. An origin that fails to parse matches only the record without an origin, as in
    /// [`Self::recent_labels`]. Pass [`crate::WalletDescriptor::abbreviated_origin`] as `origin`.
    pub fn label_for(
        &self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
    ) -> Option<&str> {
        let reference = parse::validate_reference(record_type, reference, self.network).ok()?;
        let own_origin = origin.and_then(|text| parse::parse_origin(text).ok());
        let own = own_origin.map(|o| (record_type, reference.clone(), Some(o)));
        let shared = (record_type, reference, None);
        [
            own.and_then(|key| self.records.get(&key)),
            self.records.get(&shared),
        ]
        .into_iter()
        .flatten()
        .filter_map(|rec| rec.label.as_deref())
        .find(|text| !text.trim().is_empty())
    }

    /// `records` iterates over all stored records in canonical deterministic order.
    pub fn records(&self) -> impl Iterator<Item = &Bip329Record> {
        self.records.values()
    }

    /// `set_label` sets or clears the label of `(record_type, reference)` for the wallet with
    /// the BIP-329 `origin`.
    ///
    /// A label goes into the record with that origin, so other accounts keep their own labels.
    /// Clearing also clears the origin-free record, so [`Self::label_for`] can't bring a cleared
    /// label back through its fallback. A cleared record stays only while it keeps an `origin` or
    /// a `spendable` flag. Each run of tabs, carriage returns, and line feeds in `label` becomes
    /// one space, and a label that is then blank clears the record.
    pub fn set_label(
        &mut self,
        record_type: Bip329Type,
        reference: &str,
        origin: Option<&str>,
        label: &str,
    ) -> Result<(), WalletError> {
        [reference, label]
            .into_iter()
            .chain(origin)
            .try_for_each(crate::screen::refuse_secret)?;
        let label = normalize_label(label)?;
        let own = self.canonical_key(record_type, reference, origin)?;
        if label.trim().is_empty() {
            self.clear_label(own)
        } else {
            self.write_label(own, &label)
        }
    }

    /// Writes `text` into the record at `key` and creates that record when it's missing.
    fn write_label(&mut self, key: RecordKey, text: &str) -> Result<(), WalletError> {
        if self.records.contains_key(&key) {
            let set = |rec: &mut Bip329Record| rec.label = Some(text.to_owned());
            let keys = std::slice::from_ref(&key);
            edit_records_checked(&mut self.records, &mut self.total_bytes, keys, set)?;
        } else {
            let mut rec = empty_record(key.0, key.1.clone());
            rec.origin.clone_from(&key.2);
            rec.spendable = self.inherited_spendable(key.0, &key.1);
            rec.label = Some(text.to_owned());
            self.insert_checked(key.clone(), rec)?;
        }
        self.recency.touch(&key);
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
        edit_records_checked(&mut self.records, &mut self.total_bytes, &keys, clear)?;
        keys.iter().for_each(|key| self.recency.forget(key));
        Ok(())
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
}

#[path = "store_merge.rs"]
mod merge;

#[path = "store_recent.rs"]
mod recent;

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
