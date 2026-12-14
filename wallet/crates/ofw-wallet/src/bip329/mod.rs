//! This module implements BIP-329 label records, Sparrow coin-freeze sync, and JSONL I/O.

mod caps;
mod origin;
mod parse;
mod store;

use std::collections::BTreeMap;
use std::fmt;

use caps::{edit_records_checked, record_bytes};

#[cfg(test)]
pub(crate) use caps::serializations_during;
pub(crate) use parse::{normalize_label, parse_record_value, record_to_value};
pub use store::LabelStore;

/// Maximum label byte length (64 KiB cap).
pub const MAX_LABEL_BYTES: usize = 65_536;

/// Maximum BIP-329 origin hint byte length (2 KiB cap).
pub const MAX_ORIGIN_BYTES: usize = 2_048;

/// Maximum whole-document BIP-329 JSONL import size in bytes (16 MiB cap).
pub const MAX_BIP329_BYTES: usize = 16 * 1024 * 1024;

/// Maximum cumulative number of BIP-329 records stored in a [`LabelStore`].
pub const MAX_BIP329_RECORDS: usize = 100_000;

/// This names the six BIP-329 record types that the store supports.
///
/// The store skips records of the newer `spscan` type, as it skips every unknown type.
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
///
/// The store counts each record as its exact compact JSON line plus one newline. An export thus
/// never exceeds this cap and always re-imports under `MAX_BIP329_BYTES`.
pub(crate) const MAX_STORE_BYTES: usize = 12 * 1024 * 1024;

/// This keys one stored record by type, normalized reference, and normalized origin.
pub(super) type RecordKey = (Bip329Type, String, Option<String>);

/// This maps each record key to its record in canonical export order.
pub(super) type RecordMap = BTreeMap<RecordKey, Bip329Record>;

pub(super) fn empty_record(record_type: Bip329Type, reference: String) -> Bip329Record {
    Bip329Record {
        record_type,
        reference,
        label: None,
        origin: None,
        spendable: None,
    }
}

/// Reports whether `rec` has no label and no freeze flag. The store never keeps such a record,
/// also when the record has an origin.
pub(super) fn is_empty_record(rec: &Bip329Record) -> bool {
    rec.label.is_none() && rec.spendable.is_none()
}

pub(super) fn record_key(record: &Bip329Record) -> RecordKey {
    (
        record.record_type,
        record.reference.clone(),
        record.origin.clone(),
    )
}
