//! Durable `enclave-pending` record (`OFWPEND1`) tracking Secure Enclave keys in flight.

mod erase;
mod format;
mod record;
mod settle;
pub(crate) mod tags;
#[cfg(test)]
mod tests_erase;
#[cfg(test)]
mod tests_erase_proof;
#[cfg(test)]
mod tests_format;
#[cfg(test)]
mod tests_never_delete;
#[cfg(test)]
mod tests_rollback;
#[cfg(test)]
mod tests_settle;
#[cfg(test)]
mod tests_sweep;
mod types;

pub use erase::erase_enclave_keys;
pub use format::{
    MAX_PENDING_ENTRIES, MAX_PENDING_LEN, MAX_TAG_LEN, MIN_PENDING_ENTRIES, MIN_TAG_LEN,
    PENDING_DIGEST_LEN, PENDING_ENTRY_FIXED_LEN, PENDING_HEADER_LEN, PENDING_MAGIC,
};
pub use types::{PendingEntry, PendingError, PendingKind, PendingOrigin, PendingRecord};

pub(crate) use record::{
    classify_empty_root, merged_record, prepare_add_pending, prepare_rekey_pending,
    refuse_recorded_root,
};
#[cfg(test)]
pub(crate) use settle::live_enclave_tags;
pub(crate) use settle::{discard_panic, settle, settle_skipping, Proof};

use crate::cleanup::CleanupError;
use crate::platform::Env;

/// Returns the pending Secure Enclave application tags recorded in `enclave-pending`.
///
/// Returns an empty vector when no record exists. Returns [`CleanupError::PendingRecord`] if the
/// record on disk is invalid or belongs to an unsupported platform.
pub fn pending_enclave_tags(env: &mut Env<'_>) -> Result<Vec<String>, CleanupError> {
    let Some(bytes) = env.root.read_pending().map_err(CleanupError::Io)? else {
        return Ok(Vec::new());
    };
    let record = PendingRecord::parse(&bytes).map_err(|_| CleanupError::PendingRecord)?;
    Ok(record
        .entries()
        .iter()
        .map(|entry| entry.tag().to_string())
        .collect())
}
