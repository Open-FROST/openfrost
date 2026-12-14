//! This module implements BIP-329 label records, Sparrow coin-freeze sync, and JSONL I/O.

mod parse;
mod store;

use std::fmt;

pub(crate) use parse::{
    parse_record_value, record_to_value, validate_label_text, validate_store_for_network,
};
pub use store::LabelStore;

/// Maximum label byte length (64 KiB cap).
pub const MAX_LABEL_BYTES: usize = 65_536;

/// Maximum BIP-329 origin hint byte length (2 KiB cap).
pub const MAX_ORIGIN_BYTES: usize = 2_048;

/// Maximum whole-document BIP-329 JSONL import size in bytes (16 MiB cap).
pub const MAX_BIP329_BYTES: usize = 16 * 1024 * 1024;

/// Maximum cumulative number of BIP-329 records stored in a [`LabelStore`].
pub const MAX_BIP329_RECORDS: usize = 100_000;

/// This names the six standard BIP-329 label record types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Bip329Type {
    /// Transaction label (`"tx"`).
    Tx,
    /// Address label (`"addr"`).
    Addr,
    /// Public key label (`"pubkey"`).
    Pubkey,
    /// Spent input label (`"input"`).
    Input,
    /// Transaction output label and spendable flag (`"output"`).
    Output,
    /// Extended public key label (`"xpub"`).
    Xpub,
}

impl Bip329Type {
    /// `as_str` returns the exact BIP-329 JSON `"type"` string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tx => "tx",
            Self::Addr => "addr",
            Self::Pubkey => "pubkey",
            Self::Input => "input",
            Self::Output => "output",
            Self::Xpub => "xpub",
        }
    }
}

/// This holds one validated BIP-329 label record.
///
/// Its [`fmt::Debug`] omits references, labels, and origins so user metadata never enters logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Bip329Record {
    /// This is the BIP-329 record category.
    pub record_type: Bip329Type,
    /// This is the normalized Bitcoin reference string (`ref`).
    pub reference: String,
    /// This is the optional UTF-8 label text bounded at 64 KiB.
    pub label: Option<String>,
    /// This is the optional BIP-380 origin hint.
    pub origin: Option<String>,
    /// This records coin spendability on `output` records (`Some(false)` means frozen).
    pub spendable: Option<bool>,
}

impl fmt::Debug for Bip329Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bip329Record")
            .field("record_type", &self.record_type)
            .field("has_label", &self.label.is_some())
            .field("spendable", &self.spendable)
            .finish()
    }
}

/// Cumulative byte ceiling across all stored BIP-329 records (12 MiB, fitting 16 MiB snapshots).
pub(crate) const MAX_STORE_BYTES: usize = 12 * 1024 * 1024;

pub(super) fn empty_record(record_type: Bip329Type, reference: String) -> Bip329Record {
    Bip329Record {
        record_type,
        reference,
        label: None,
        origin: None,
        spendable: None,
    }
}

pub(super) fn is_empty_record(rec: &Bip329Record) -> bool {
    rec.label.is_none() && rec.origin.is_none() && rec.spendable.is_none()
}

pub(super) fn record_bytes(rec: &Bip329Record) -> usize {
    rec.reference
        .len()
        .saturating_add(rec.label.as_ref().map_or(0, String::len))
        .saturating_add(rec.origin.as_ref().map_or(0, String::len))
        .saturating_add(48)
}

pub(super) fn record_key(record: &Bip329Record) -> (Bip329Type, String, Option<String>) {
    (
        record.record_type,
        record.reference.clone(),
        record.origin.clone(),
    )
}

pub(super) fn stage_jsonl_records(
    existing: &std::collections::BTreeMap<(Bip329Type, String, Option<String>), Bip329Record>,
    jsonl: &str,
    expected_net: crate::WalletNetwork,
) -> Result<Vec<Bip329Record>, crate::WalletError> {
    let (mut staged, mut new_keys) = (Vec::new(), std::collections::BTreeSet::new());
    for line in jsonl.lines().filter(|l| !l.trim().is_empty()) {
        let Some(rec) = parse::parse_line_optional(line, expected_net)? else {
            continue;
        };
        if staged.len() >= MAX_BIP329_RECORDS {
            return Err(crate::WalletError::InvalidLabelRecord);
        }
        let key = record_key(&rec);
        if !existing.contains_key(&key) {
            new_keys.insert(key);
            if existing.len().saturating_add(new_keys.len()) > MAX_BIP329_RECORDS {
                return Err(crate::WalletError::InvalidLabelRecord);
            }
        }
        staged.push(rec);
    }
    Ok(staged)
}

pub(super) fn update_labels_in_map(
    records: &mut std::collections::BTreeMap<(Bip329Type, String, Option<String>), Bip329Record>,
    total_bytes: &mut usize,
    keys: &[(Bip329Type, String, Option<String>)],
    cleaned: Option<&str>,
) -> Result<(), crate::WalletError> {
    let next = projected_label_bytes(records, *total_bytes, keys, cleaned);
    if next > MAX_STORE_BYTES {
        return Err(crate::WalletError::LabelTooLarge);
    }
    for key in keys {
        if let Some(rec) = records.get_mut(key) {
            rec.label = cleaned.map(str::to_owned);
            if is_empty_record(rec) {
                records.remove(key);
            }
        }
    }
    *total_bytes = next;
    Ok(())
}

fn projected_label_bytes(
    records: &std::collections::BTreeMap<(Bip329Type, String, Option<String>), Bip329Record>,
    total_bytes: usize,
    keys: &[(Bip329Type, String, Option<String>)],
    cleaned: Option<&str>,
) -> usize {
    keys.iter().fold(total_bytes, |acc, key| {
        let Some(rec) = records.get(key) else {
            return acc;
        };
        let base = acc.saturating_sub(record_bytes(rec));
        let mut tmp = rec.clone();
        tmp.label = cleaned.map(str::to_owned);
        if is_empty_record(&tmp) {
            base
        } else {
            base.saturating_add(record_bytes(&tmp))
        }
    })
}

#[cfg(test)]
mod tests {
    use bitcoin::hashes::Hash;
    use bitcoin::{OutPoint, Txid};

    use super::{Bip329Record, Bip329Type, LabelStore, MAX_BIP329_RECORDS};
    use crate::{WalletError, WalletNetwork};

    fn fill_to_cap() -> LabelStore {
        let mut store = LabelStore::new();
        for i in 0..MAX_BIP329_RECORDS {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
            store
                .upsert_record(Bip329Record {
                    record_type: Bip329Type::Tx,
                    reference: Txid::from_byte_array(bytes).to_string(),
                    label: Some("x".into()),
                    origin: None,
                    spendable: None,
                })
                .unwrap();
        }
        store
    }

    #[test]
    fn cumulative_record_cap_blocks_excess_sets_and_imports() {
        let mut store = fill_to_cap();
        assert_eq!(store.len(), MAX_BIP329_RECORDS);
        let extra = Txid::from_byte_array([0xff; 32]);
        let r = store.set_label(
            Bip329Type::Tx,
            extra.to_string(),
            "over",
            WalletNetwork::Main,
        );
        assert_eq!(r, Err(WalletError::InvalidLabelRecord));
        assert_eq!(
            store.set_output_spendable(OutPoint::new(extra, 0), false),
            Err(WalletError::InvalidLabelRecord)
        );
        let line = format!(r#"{{"type":"tx","ref":"{extra}","label":"over"}}"#);
        assert_eq!(
            store.import_jsonl(&line, WalletNetwork::Main),
            Err(WalletError::InvalidLabelRecord)
        );
        assert_eq!(store.len(), MAX_BIP329_RECORDS);
    }
}
