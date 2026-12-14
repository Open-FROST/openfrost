//! Wallet probe and keychain or password open flows.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    start, Keyring, MissingFloor, Password, Platform, RekeyClock, Root, SlotId, Start, StateError,
    States, Store,
};

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::erase_record::erase_pending;
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    password_slot_ids, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env,
    WalletProbe,
};
use crate::unlock_ops::{open_matching_password_slot, open_via_keychain_or_staging};
use crate::wallet_session::OpenedWallet;
use crate::{FormatError, StorageError};

/// Inspects `dir` without unlocking, reporting whether the directory is empty or locked.
pub fn probe_wallet(
    dir: &Path,
    keychain: &dyn KeychainBackend,
) -> Result<WalletProbe, StorageError> {
    let mut root = match HardenedRoot::open_existing(dir.to_path_buf()) {
        Ok(root) => root,
        Err(StorageError::NotFound) => return Ok(WalletProbe::Empty),
        Err(err) => return Err(err),
    };
    if erase_pending(&root)? {
        return Ok(WalletProbe::ErasePending);
    }
    let Some(bytes) = root
        .read_keyring()
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?
    else {
        return Ok(WalletProbe::Empty);
    };
    let keyring = Keyring::parse(&bytes, Platform::Desktop)
        .map_err(|e| StorageError::KeyslotStart(ofw_keyslot::StartError::Format(e)))?;
    probe_locked_keyring(root.path(), &keyring, keychain)
}

fn probe_locked_keyring(
    dir: &Path,
    keyring: &Keyring,
    keychain: &dyn KeychainBackend,
) -> Result<WalletProbe, StorageError> {
    let store_id = keyring.header().store_id;
    let pw_slots = password_slot_ids(keyring);
    let coverage = probe_keychain_slots(dir, store_id, &pw_slots, keychain)?;
    Ok(WalletProbe::Locked {
        store_id,
        generation: keyring.header().generation,
        slot_count: keyring.slots().len(),
        has_keychain_unlock: coverage.is_some_and(|c| c.items > 0 || c.staged),
        has_fallback_password: coverage.map(|c| pw_slots.len() > c.covered_slots()),
    })
}

/// How many password slots have a live keychain item, and whether a staged item exists.
#[derive(Clone, Copy)]
struct KeychainCoverage {
    items: usize,
    staged: bool,
}

impl KeychainCoverage {
    /// A staged item stands for the one slot that a crashed create made.
    fn covered_slots(self) -> usize {
        if self.items > 0 {
            self.items
        } else {
            usize::from(self.staged)
        }
    }
}

/// Counts keychain items for `pw_slots`, or returns `None` when there is no keychain backend.
fn probe_keychain_slots(
    dir: &Path,
    store_id: ofw_keyslot::StoreId,
    pw_slots: &[SlotId],
    keychain: &dyn KeychainBackend,
) -> Result<Option<KeychainCoverage>, StorageError> {
    if pw_slots.is_empty() {
        return Ok(Some(KeychainCoverage {
            items: 0,
            staged: false,
        }));
    }
    if !keychain.supports_floor() {
        return Ok(None);
    }
    let holds_secret = |acct: &str| -> Result<bool, StorageError> {
        Ok(keychain
            .get(KeychainDomain::UnlockSecret, acct)?
            .is_some_and(|s| s.len() == UNLOCK_SECRET_LEN))
    };
    let mut items = 0;
    for &slot_id in pw_slots {
        items += usize::from(holds_secret(&pwslot_account(store_id, slot_id))?);
    }
    let staged = holds_secret(&staging_account_for_dir(dir)?)?;
    Ok(Some(KeychainCoverage { items, staged }))
}

/// Opens an existing wallet at `dir` using its keychain unlock secret (promoting staged secrets).
pub fn open_with_keychain(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    let (mut root, mut states, keyring) = start_existing_wallet(dir, keychain)?;
    let staging = staging_account_for_dir(root.path())?;
    let store = open_via_keychain_or_staging(
        &mut root,
        &mut states,
        &keyring,
        &staging,
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &staging, keychain)
}

/// Opens an existing wallet at `dir` using a user-supplied password.
pub fn open_with_password(
    dir: &Path,
    password: &Password,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    password.validate()?;
    let (mut root, mut states, keyring) = start_existing_wallet(dir, keychain)?;
    let staging = staging_account_for_dir(root.path())?;
    let (store, _) = open_matching_password_slot(
        &mut root,
        &mut states,
        &keyring,
        password,
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &staging, keychain)
}

fn start_existing_wallet(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
) -> Result<(HardenedRoot, WalletStates, Keyring), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    if erase_pending(&root)? {
        return Err(StorageError::ErasePending);
    }
    let mut states = WalletStates::new(
        root.path().to_path_buf(),
        root.dir_fd(),
        root.dev_ino(),
        RekeyClock::at_rekey(0, 0),
    );
    let start_res = with_desktop_env(&mut root, &mut states, keychain, |env| {
        start(env, Platform::Desktop)
    })
    .map_err(StorageError::KeyslotStart)?;
    match start_res {
        Start::Empty => Err(StorageError::NotFound),
        Start::Keyring(keyring) => {
            root.apply_time_machine_exclusion();
            Ok((root, states, keyring))
        }
    }
}

fn finish_open(
    mut root: HardenedRoot,
    mut states: WalletStates,
    mut store: Store,
    staging: &str,
    keychain: &mut dyn KeychainBackend,
) -> Result<OpenedWallet, StorageError> {
    let state_key = with_desktop_env(&mut root, &mut states, keychain, |env| store.state_key(env))
        .map_err(|_| StorageError::Locked)?;
    let adopt_res = states.adopt(store.state_gen(), &state_key);
    drop(state_key);
    adopt_res.map_err(|err| match err {
        StateError::Corrupt => StorageError::AuthFailed,
        StateError::Io => StorageError::Io("adopt_state", std::io::ErrorKind::Other),
        StateError::Unavailable => StorageError::Format(FormatError::Capacity),
    })?;
    let issue = sweep_orphan_unlock_items(store.store_id(), &store.slot_ids(), staging, keychain);
    let mut wallet = OpenedWallet::from_parts(root, states, store);
    wallet.keychain_issue = issue;
    Ok(wallet)
}
