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
//! in a fixed-capacity [`ofw_secret::Secret`] that wipes its memory with volatile zero writes on
//! clear and drop. AEAD sealing and unsealing operate in place inside exact-capacity `Secret`
//! buffers, and all error and `Debug` representations omit file paths, secret bytes and secret
//! lengths.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

mod entropy;
mod error;
mod floor;
mod fs_atomic;
mod fs_unix;
mod keychain;
#[cfg(target_os = "macos")]
mod mac_cf;
#[cfg(target_os = "macos")]
mod mac_keychain;
#[cfg(all(test, target_os = "macos"))]
mod mac_tests;
mod root;
#[cfg(all(test, unix))]
mod tests_fs;

pub use entropy::{draw_nonce, draw_secret_32, OsEntropy};
pub use error::{BackupWarning, FormatError, KeychainError, StorageError};
pub use floor::KeychainFloor;
pub use keychain::{
    floor_account, pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
    DEFAULT_SERVICE_PREFIX, MAX_KEYCHAIN_ITEM_BYTES,
};
#[cfg(target_os = "macos")]
pub use mac_keychain::MacKeychain;
pub use root::HardenedRoot;
