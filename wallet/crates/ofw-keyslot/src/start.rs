//! This module inspects a store root before unlock and removes creation leftovers.

use core::fmt;

use crate::format::{FormatError, Keyring, Platform};
use crate::keystore_calls::delete_alias_if_present;
use crate::pending::classify_empty_root;
use crate::platform::{
    parse_state_name, Env, IoError, KeyError, BIND_ALIAS_PREFIX, FACTOR_ALIAS_PREFIX,
};

/// State of an `enclave-pending` record found when no `keyring` exists in the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingRecordState {
    /// A valid record written by an unfinished [`crate::Store::create`] (origin `0x01`).
    Create {
        /// Number of pending entries recorded.
        entries: usize,
    },
    /// A valid record written by a change on an existing store (origin `0x02`).
    Change {
        /// Number of pending entries recorded.
        entries: usize,
    },
    /// An `enclave-pending` file is present but malformed, corrupt or for another platform.
    Invalid,
}

impl fmt::Display for PendingRecordState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create { entries } => {
                write!(f, "unfinished create record with {entries} pending keys")
            }
            Self::Change { entries } => {
                write!(f, "change record with {entries} pending keys")
            }
            Self::Invalid => f.write_str("invalid pending Enclave key record"),
        }
    }
}

/// This enum reports the store root state before any unlock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// No keyring file exists, and any creation leftovers have been removed.
    Empty,
    /// A parsed, unauthenticated keyring is ready to list slots for unlock.
    Keyring(Keyring),
}

/// This enum names why [`start`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// Root storage failed while cleaning `keyring.tmp`, reading `keyring` or erasing leftovers.
    Io(IoError),
    /// The phone hardware keystore failed while deleting creation leftovers.
    Keystore(KeyError),
    /// The existing `keyring` failed format validation.
    Format(FormatError),
    /// No `keyring` exists while an `enclave-pending` record is present; no Enclave key or state
    /// directory was deleted, so the app can offer to restore the keyring or erase the store.
    PendingRecord(PendingRecordState),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Io(err) => err.fmt(f),
            StartError::Keystore(err) => err.fmt(f),
            StartError::Format(err) => err.fmt(f),
            StartError::PendingRecord(state) => {
                write!(f, "no keyring is present alongside a {state}")
            }
        }
    }
}

impl std::error::Error for StartError {}

/// Inspects the root directory before unlock, removing only `keyring.tmp` when a keyring exists.
///
/// Callers must pass this build's own [`Platform`] in `platform`. When no `keyring` file exists
/// and an `enclave-pending` record is present on platform 2 or 3, this function deletes no Enclave
/// key, keeps the record and state directories intact and returns [`StartError::PendingRecord`]
/// so the app can offer to restore the keyring. Otherwise, when no `keyring` file exists, every
/// state directory named `state-` and exactly 16 hex digits of either case and, on the phone,
/// every alias under `openfrost.bind.` and `openfrost.ks.` are removed as creation leftovers.
pub fn start(env: &mut Env<'_>, platform: Platform) -> Result<Start, StartError> {
    env.root.delete_temp().map_err(StartError::Io)?;
    let Some(bytes) = env.root.read_keyring().map_err(StartError::Io)? else {
        if platform != Platform::Phone {
            if let Some(pending) = env.root.read_pending().map_err(StartError::Io)? {
                return Err(StartError::PendingRecord(classify_empty_root(
                    &pending, platform,
                )));
            }
        }
        clean_creation_leftovers(env, platform)?;
        return Ok(Start::Empty);
    };
    let keyring = Keyring::parse(&bytes, platform).map_err(StartError::Format)?;
    Ok(Start::Keyring(keyring))
}

fn clean_creation_leftovers(env: &mut Env<'_>, platform: Platform) -> Result<(), StartError> {
    for name in env.root.states().map_err(StartError::Io)? {
        if parse_state_name(&name).is_some() {
            env.root.erase_state(&name).map_err(StartError::Io)?;
        }
    }
    env.root.sync_root().map_err(StartError::Io)?;
    if platform == Platform::Phone {
        let aliases = env.keystore.aliases().map_err(StartError::Keystore)?;
        let mut bind_aliases = Vec::new();
        let mut factor_aliases = Vec::new();
        for alias in aliases {
            if alias.starts_with(BIND_ALIAS_PREFIX) {
                bind_aliases.push(alias);
            } else if alias.starts_with(FACTOR_ALIAS_PREFIX) {
                factor_aliases.push(alias);
            }
        }
        for alias in bind_aliases.into_iter().chain(factor_aliases) {
            delete_alias_if_present(env.keystore, &alias).map_err(StartError::Keystore)?;
        }
    }
    Ok(())
}
