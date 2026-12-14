//! This module enforces the BIP-329 record-count and byte caps of a [`super::LabelStore`].

#[cfg(test)]
use std::cell::Cell;
use std::collections::BTreeSet;

use crate::bip329::{
    is_empty_record, parse, record_key, record_to_value, Bip329Record, RecordKey, RecordMap,
    MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::{WalletError, WalletNetwork};

/// Returns the exact bytes one record adds to a JSON Lines export: its compact line and a newline.
///
/// Counting the printed line covers JSON escapes, such as `\u0001` for a control byte, and every
/// optional field, such as a synced `spendable` flag.
pub(crate) fn record_bytes(rec: &Bip329Record) -> usize {
    #[cfg(test)]
    RECORD_BYTES_CALLS.with(|calls| calls.set(calls.get() + 1));
    record_to_value(rec).to_string().len().saturating_add(1)
}

#[cfg(test)]
thread_local! {
    /// Counts the [`record_bytes`] calls of this thread, so tests can bound the work of an import.
    pub(crate) static RECORD_BYTES_CALLS: Cell<usize> = const { Cell::new(0) };
}

/// Runs `work` and returns how many records it serialized to count their bytes.
#[cfg(test)]
pub(crate) fn serializations_during(work: impl FnOnce()) -> usize {
    RECORD_BYTES_CALLS.with(|calls| calls.set(0));
    work();
    RECORD_BYTES_CALLS.with(Cell::get)
}

/// Parses every known record in `jsonl` and checks the cumulative record cap against `existing`.
pub(crate) fn stage_jsonl_records(
    existing: &RecordMap,
    jsonl: &str,
    expected_net: WalletNetwork,
) -> Result<Vec<Bip329Record>, WalletError> {
    let (mut staged, mut new_keys) = (Vec::new(), BTreeSet::new());
    for line in jsonl.lines().filter(|l| !l.trim().is_empty()) {
        let Some(rec) = parse::parse_line_optional(line, expected_net)? else {
            continue;
        };
        if staged.len() >= MAX_BIP329_RECORDS {
            return Err(WalletError::InvalidLabelRecord);
        }
        let key = record_key(&rec);
        if !existing.contains_key(&key) {
            new_keys.insert(key);
            if existing.len().saturating_add(new_keys.len()) > MAX_BIP329_RECORDS {
                return Err(WalletError::InvalidLabelRecord);
            }
        }
        staged.push(rec);
    }
    Ok(staged)
}

/// Applies `edit` to each record under `keys` only if the store then stays within
/// `MAX_STORE_BYTES`. On error nothing changes. A record that the edit leaves empty is removed.
pub(crate) fn edit_records_checked(
    records: &mut RecordMap,
    total_bytes: &mut usize,
    keys: &[RecordKey],
    edit: impl Fn(&mut Bip329Record),
) -> Result<(), WalletError> {
    let (next, edited) = project_edits(records, *total_bytes, keys, edit);
    if next > MAX_STORE_BYTES {
        return Err(WalletError::LabelTooLarge);
    }
    for (key, new) in edited {
        if is_empty_record(&new) {
            records.remove(&key);
        } else {
            records.insert(key, new);
        }
    }
    *total_bytes = next;
    Ok(())
}

/// Returns the byte count after `edit` and the edited records, without changing `records`.
fn project_edits(
    records: &RecordMap,
    total_bytes: usize,
    keys: &[RecordKey],
    edit: impl Fn(&mut Bip329Record),
) -> (usize, Vec<(RecordKey, Bip329Record)>) {
    let mut next = total_bytes;
    let mut edited = Vec::with_capacity(keys.len());
    for key in keys {
        let Some(old) = records.get(key) else {
            continue;
        };
        let mut new = old.clone();
        edit(&mut new);
        let added = if is_empty_record(&new) {
            0
        } else {
            record_bytes(&new)
        };
        next = next.saturating_sub(record_bytes(old)).saturating_add(added);
        edited.push((key.clone(), new));
    }
    (next, edited)
}
