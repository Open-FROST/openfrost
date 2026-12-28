//! Sealed append-only wallet storage, macOS Keychain FFI and keyslot unlock flows.
//!
//! This crate stores desktop wallet state inside one whole-file ChaCha20-Poly1305 sealed log per
//! generation directory under an `ofw-keyslot` format 1 keyring. Pure-Rust submodules forbid
//! `unsafe` code, isolating platform FFI strictly to the Unix filesystem and macOS Keychain
//! adapters.
//!
//! # Secrets in memory
//!
//! Every unlock secret, state key, scoped wallet secret and plaintext serialization buffer lives
//! in a fixed-capacity [`ofw_secret::Secret`]. Dropping or clearing that buffer wipes memory with
//! volatile zero writes. AEAD sealing and unsealing run in place inside exact-capacity `Secret`
//! buffers. Every error and `Debug` format omits file paths, secret bytes and secret lengths.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

mod codec;
mod entropy;
mod erase_owner;
mod erase_record;
mod error;
mod fault;
mod floor;
mod floor_settle;
mod fs_atomic;
mod fs_open;
mod fs_unix;
mod keychain;
mod keychain_enroll;
mod layout;
#[cfg(target_os = "macos")]
mod mac_cf;
#[cfg(target_os = "macos")]
mod mac_keychain;
#[cfg(all(test, target_os = "macos"))]
mod mac_tests;
mod new_wallet;
mod pins;
mod record;
mod root;
mod seal;
mod snapshot;
mod states;
#[cfg(all(test, unix))]
mod tests_canary;
#[cfg(test)]
mod tests_codec;
#[cfg(all(test, unix))]
mod tests_crash;
#[cfg(all(test, unix))]
mod tests_crash_checks;
#[cfg(all(test, unix))]
mod tests_crash_erase;
#[cfg(all(test, unix))]
mod tests_crash_fixtures;
#[cfg(all(test, unix))]
mod tests_crash_guards;
#[cfg(all(test, unix))]
mod tests_crash_recover;
#[cfg(all(test, unix))]
mod tests_crash_scenario;
#[cfg(all(test, unix))]
mod tests_crash_session;
#[cfg(all(test, unix))]
mod tests_crash_support;
#[cfg(all(test, unix))]
mod tests_crash_syncs;
#[cfg(all(test, unix))]
mod tests_crash_targets;
#[cfg(all(test, unix))]
mod tests_create;
#[cfg(all(test, unix))]
mod tests_create_fallback;
#[cfg(all(test, unix))]
mod tests_create_finish;
#[cfg(all(test, unix))]
mod tests_create_keychain;
#[cfg(all(test, unix))]
mod tests_create_modes;
#[cfg(all(test, unix))]
mod tests_draws;
#[cfg(all(test, unix))]
mod tests_duplicates;
#[cfg(all(test, unix))]
mod tests_erase;
#[cfg(all(test, unix))]
mod tests_erase_copies;
#[cfg(all(test, unix))]
mod tests_erase_recovery;
#[cfg(all(test, unix))]
mod tests_erase_wipe;
#[cfg(all(test, unix))]
mod tests_faulty_keychain;
#[cfg(all(test, unix))]
mod tests_floor;
#[cfg(all(test, unix))]
mod tests_floor_change;
#[cfg(all(test, unix))]
mod tests_floor_race;
#[cfg(all(test, unix))]
mod tests_fs;
#[cfg(all(test, unix))]
mod tests_fs_hardening;
#[cfg(all(test, unix))]
mod tests_housekeeping;
#[cfg(all(test, unix))]
mod tests_lifecycle;
#[cfg(all(test, unix))]
mod tests_lifecycle_hardening;
#[cfg(all(test, unix))]
mod tests_lifecycle_ops;
#[cfg(all(test, unix))]
mod tests_permissions;
#[cfg(all(test, unix))]
mod tests_planned_keychain;
#[cfg(all(test, unix))]
mod tests_probe;
#[cfg(all(test, unix))]
mod tests_restore;
#[cfg(all(test, unix))]
mod tests_snapshot;
#[cfg(all(test, unix))]
mod tests_snapshot_crash;
#[cfg(all(test, unix))]
mod tests_snapshot_identity;
#[cfg(all(test, unix))]
mod tests_snapshot_limits;
#[cfg(all(test, unix))]
mod tests_state_errors;
#[cfg(all(test, unix))]
mod tests_umask;
#[cfg(all(test, unix))]
mod tests_umask_slots;
mod unlock;
mod unlock_ops;
mod wallet_create;
mod wallet_dir;
mod wallet_erase;
mod wallet_ops;
mod wallet_records;
mod wallet_session;

#[cfg(feature = "fuzzing")]
pub use codec::fuzz_decode_plaintext;
pub use entropy::{draw_nonce, draw_unlock_secret, OsEntropy, StorageDraw, StorageEntropy};
pub use error::{BackupWarning, FormatError, KeychainError, StorageError};
pub use floor::KeychainFloor;
pub use keychain::{
    floor_account, pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
    DEFAULT_SERVICE_PREFIX, MAX_KEYCHAIN_ITEM_BYTES,
};
#[cfg(target_os = "macos")]
pub use mac_keychain::MacKeychain;
pub use pins::WalletPinStore;
pub use record::{
    AppendedEvent, RecordKey, MAX_CONFIGS, MAX_CONFIGS_SECTION_BYTES, MAX_CONFIG_VALUE_BYTES,
    MAX_EVENTS, MAX_EVENTS_SECTION_BYTES, MAX_EVENT_PAYLOAD_BYTES, MAX_PLAINTEXT_BYTES,
    MAX_RECORD_KEY_LEN, MAX_SEALED_FILE_BYTES, MAX_SECRETS, MAX_SECRET_VALUE_BYTES,
    MAX_SNAPSHOT_BYTES, MAX_TLS_PINS,
};
pub use root::HardenedRoot;
#[cfg(feature = "fuzzing")]
pub use seal::{fuzz_seal_empty, fuzz_seal_raw, fuzz_unseal_state};
pub use snapshot::WalletSnapshotStore;
pub use unlock::{CreateAuth, Reauth, WalletProbe};
pub use wallet_create::create_wallet;
pub use wallet_dir::{
    open_with_keychain, open_with_password, probe_wallet, repair_wallet_permissions,
};
pub use wallet_erase::{erase_wallet, EraseWarning};
pub use wallet_session::OpenedWallet;
