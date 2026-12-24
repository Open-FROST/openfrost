//! Keyslots that seal one master key to every slot of factors, for the wallet and the phone signer.
//!
//! Use [`HardwareKeystore`] to add security keys and Touch ID to a phone or desktop keystore.

#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]
#![warn(missing_docs)]

mod change;
mod cleanup;
mod commit;
mod derive;
mod dir_root;
mod entropy;
#[cfg(test)]
mod fakes;
mod format;
mod hardware;
mod keychain;
mod keys;
mod keystore_calls;
mod open;
mod password;
mod pending;
mod platform;
mod rekey_timer;
mod slot_set;
mod start;
mod store;
#[cfg(test)]
mod vectors;
mod wipe;
mod wrap;

pub use change::{
    ChangeCause, ChangeError, CleanupIssue, KeychainPendingCause, NewFactor, NewSlot,
    PendingRecordIssue, Rekey, SlotConfigError,
};
pub use cleanup::CleanupError;
pub use derive::{bind_message, factor_message, BIND_MESSAGE_LEN, FACTOR_MESSAGE_LEN};
pub use dir_root::DirRoot;
pub use entropy::{Draw, Entropy, EntropyError};
pub use format::{
    expected_sealed_slot_set_len, expected_slot_set_plaintext_len, FactorEntry, FactorKind,
    FactorParams, FidoUv, FormatError, Header, Keyring, PasswordParams, Platform,
    SecurityKeyParams, SlotRecord, ALLOWED_PASSWORD_PARAMS, FORMAT_VERSION, HEADER_LEN,
    KEYRING_MAGIC, MAX_FACTORS, MAX_FIDO_CRED_ID_LEN, MAX_KEYRING_LEN, MAX_SECURITY_KEYS_PER_SLOT,
    MAX_SLOTS, MIN_FACTORS, MIN_FIDO_CRED_ID_LEN, MIN_SLOTS, PASSWORD_ALGORITHM_ARGON2ID,
    PINNED_ARGON2_LANES, PINNED_ARGON2_MEMORY_KIB, PINNED_ARGON2_PASSES, STATIC_HEADER_LEN,
    TRANSPORT_NFC, TRANSPORT_USB, WRAP_CT_LEN,
};
pub use hardware::{EnclaveRole, FactorId, HardwareKeystore, SecureEnclave, SecurityKey};
pub use keychain::{
    derive_keychain_output, enroll_keychain, keychain_names, DeletionIssue, DesktopKeystore,
    Keychain, KeychainNames,
};
pub use keys::{
    BindingAnswer, BindingId, FactorOutput, MasterKey, Salt, SlotId, StateKey, StoreId,
};
pub use open::{Inputs, MissingFloor, OpenError};
pub use password::{
    Password, PasswordError, MAX_PASSWORD_BYTE, MAX_PASSWORD_LEN, MIN_PASSWORD_BYTE,
    MIN_PASSWORD_LEN,
};
pub use pending::{
    erase_enclave_keys, pending_enclave_tags, PendingEntry, PendingError, PendingKind,
    PendingOrigin, PendingRecord, MAX_PENDING_ENTRIES, MAX_PENDING_LEN, MAX_TAG_LEN,
    MIN_PENDING_ENTRIES, MIN_TAG_LEN, PENDING_DIGEST_LEN, PENDING_ENTRY_FIXED_LEN,
    PENDING_HEADER_LEN, PENDING_MAGIC,
};
pub use platform::{
    binding_alias, factor_alias, state_dir_name, Env, FloorError, IoError, KeyError, KeyRole,
    Keystore, NoKeystore, Root, StateError, States, VersionFloor, BIND_ALIAS_PREFIX,
    FACTOR_ALIAS_PREFIX, STATE_DIR_PREFIX,
};
pub use rekey_timer::{RekeyClock, REKEY_DAYS, REKEY_SECONDS, SECONDS_PER_DAY};
pub use slot_set::SlotSetError;
pub use store::{start, Fresh, Locked, PendingRecordState, Start, StartError, Store};
