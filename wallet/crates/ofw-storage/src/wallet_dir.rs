//! Wallet probe, keychain/password open flows and floor-preserving directory erasure.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    start, Keyring, MissingFloor, Password, Platform, RekeyClock, Root, SlotId, Start, StateError,
    States, Store,
};

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::keychain::{pwslot_account, pwslot_prefix, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    is_password_slot, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env,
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
    let pw_slots: Vec<SlotId> = keyring
        .slots()
        .iter()
        .filter(|s| is_password_slot(keyring, s.id))
        .map(|s| s.id)
        .collect();
    let (kc_matches, has_staged) = probe_keychain_slots(dir, store_id, &pw_slots, keychain)?;
    let kc_covered = if kc_matches > 0 {
        kc_matches
    } else {
        usize::from(has_staged)
    };
    Ok(WalletProbe::Locked {
        store_id,
        generation: keyring.header().generation,
        slot_count: keyring.slots().len(),
        has_keychain_unlock: kc_matches > 0 || has_staged,
        has_fallback_password: pw_slots.len() > kc_covered,
    })
}

fn probe_keychain_slots(
    dir: &Path,
    store_id: ofw_keyslot::StoreId,
    pw_slots: &[SlotId],
    keychain: &dyn KeychainBackend,
) -> Result<(usize, bool), StorageError> {
    if !keychain.supports_floor() {
        return Ok((0, false));
    }
    let mut matches = 0usize;
    for &slot_id in pw_slots {
        let acct = pwslot_account(store_id, slot_id);
        if keychain
            .get(KeychainDomain::UnlockSecret, &acct)?
            .is_some_and(|s| s.len() == UNLOCK_SECRET_LEN)
        {
            matches += 1;
        }
    }
    let staged_acct = staging_account_for_dir(dir)?;
    let has_staged = keychain
        .get(KeychainDomain::UnlockSecret, &staged_acct)?
        .is_some_and(|s| s.len() == UNLOCK_SECRET_LEN);
    Ok((matches, has_staged))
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
    sweep_orphan_unlock_items(store.store_id(), &store.slot_ids(), staging, keychain);
    Ok(OpenedWallet::from_parts(root, states, store))
}

/// Erases a verified desktop wallet's allowlisted files and unlock secrets, preserving `VersionFloor`.
///
/// Fails closed if `dir` lacks a parseable format 1 desktop `keyring`, if reading or wiping fails,
/// or if unrelated non-wallet files remain in `dir`.
pub fn erase_wallet(dir: &Path, keychain: &mut dyn KeychainBackend) -> Result<(), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    let bytes = root
        .read_keyring()
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?
        .ok_or(StorageError::NotFound)?;
    let keyring = Keyring::parse(&bytes, Platform::Desktop)
        .map_err(|e| StorageError::KeyslotStart(ofw_keyslot::StartError::Format(e)))?;
    let store_id = keyring.header().store_id;
    if keychain.supports_floor() {
        let staging = staging_account_for_dir(root.path())?;
        keychain.delete(KeychainDomain::UnlockSecret, &staging)?;
        let prefix = pwslot_prefix(store_id);
        for acct in keychain.list_accounts(KeychainDomain::UnlockSecret)? {
            if acct.starts_with(&prefix) {
                keychain.delete(KeychainDomain::UnlockSecret, &acct)?;
            }
        }
    }
    root.erase_locked_dir()
}
