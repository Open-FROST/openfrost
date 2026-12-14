//! This module imports, inserts, and merges validated records into a [`LabelStore`] within its
//! caps.

use crate::bip329::{
    record_bytes, record_key, stage_jsonl_records, Bip329Record, RecordKey, MAX_BIP329_BYTES,
    MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::WalletError;

use super::LabelStore;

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
        for record in staged {
            next.upsert_record(record)?;
        }
        *self = next;
        Ok(count)
    }

    /// Inserts or merges one already-validated BIP-329 record while keeping output freeze state
    /// synchronized across origins and enforcing cumulative byte bounds.
    ///
    /// On error the store can hold part of the change, so callers stage the store on a clone.
    pub(crate) fn upsert_record(&mut self, mut record: Bip329Record) -> Result<(), WalletError> {
        let key = record_key(&record);
        if record.spendable.is_none() {
            record.spendable = self.inherited_spendable(record.record_type, &record.reference);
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
