//! Durable `enclave-pending` record (`OFWPEND1`) tracking Secure Enclave keys in flight.

mod format;
pub(crate) mod tags;
#[cfg(test)]
mod tests_format;
mod types;

pub use format::{
    MAX_PENDING_ENTRIES, MAX_PENDING_LEN, MAX_TAG_LEN, MIN_PENDING_ENTRIES, MIN_TAG_LEN,
    PENDING_DIGEST_LEN, PENDING_ENTRY_FIXED_LEN, PENDING_HEADER_LEN, PENDING_MAGIC,
};
pub use types::{PendingEntry, PendingError, PendingKind, PendingOrigin, PendingRecord};
