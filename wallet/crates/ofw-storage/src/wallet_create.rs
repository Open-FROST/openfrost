//! Wallet creation flows (`CreateAuth::{Keychain, Password, KeychainWithPasswordFallback}`).

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::{
    start, ChangeError, NewFactor, NewSlot, Password, Platform, RekeyClock, SlotId, Start, Store,
};
use ofw_secret::Secret;

use crate::entropy::{draw_secret_32, OsEntropy};
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{map_change_err, secret_32_to_password, staging_account_for_dir, CreateAuth};
use crate::unlock_ops::with_desktop_env;
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// Creates a brand-new desktop wallet at `dir` sealed under an `ofw-keyslot` format 1 keyring.
pub fn create_wallet(
    dir: &Path,
    auth: CreateAuth<'_>,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    if fs::symlink_metadata(dir.join("keyring")).is_ok() {
        return Err(StorageError::AlreadyExists);
    }
    match auth {
        CreateAuth::Keychain => create_keychain_only(dir, keychain, now_unix),
        CreateAuth::Password { typed, retyped } => {
            create_password_only(dir, typed, retyped, keychain, now_unix)
        }
        CreateAuth::KeychainWithPasswordFallback { typed, retyped } => {
            create_keychain_with_fallback(dir, typed, retyped, keychain, now_unix)
        }
    }
}

fn create_password_only(
    dir: &Path,
    typed: &Password,
    retyped: &Password,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    typed.validate()?;
    retyped.validate()?;
    let (mut root, mut states) = prepare_empty_dir(dir, keychain, now_unix)?;
    let factors = [NewFactor::Password { typed, retyped }];
    let store = with_desktop_env(&mut root, &mut states, keychain, |env| {
        Store::create(
            env,
            &mut OsEntropy,
            Platform::Desktop,
            &NewSlot { factors: &factors },
        )
    })
    .map_err(map_change_err)?;
    Ok(OpenedWallet::from_parts(root, states, store))
}

fn create_keychain_only(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    let (staging, secret, kc_pwd) = stage_unlock_secret(dir, keychain)?;
    let (mut root, mut states) = prepare_empty_or_cleanup(dir, &staging, keychain, now_unix)?;
    let store =
        create_store_or_cleanup(&mut root, &mut states, &kc_pwd, &kc_pwd, &staging, keychain)?;
    promote_staged_secret(&store, store.slot_ids()[0], &staging, &secret, keychain)?;
    Ok(OpenedWallet::from_parts(root, states, store))
}

fn create_keychain_with_fallback(
    dir: &Path,
    typed: &Password,
    retyped: &Password,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    typed.validate()?;
    retyped.validate()?;
    let (staging, secret, kc_pwd) = stage_unlock_secret(dir, keychain)?;
    let (mut root, mut states) = prepare_empty_or_cleanup(dir, &staging, keychain, now_unix)?;
    let store =
        create_store_or_cleanup(&mut root, &mut states, typed, retyped, &staging, keychain)?;
    let mut wallet = OpenedWallet::from_parts(root, states, store);
    let kc_slot = add_staged_keychain_slot(&mut wallet, typed, &kc_pwd, &staging, keychain)?;
    let store = wallet.store.as_ref().ok_or(StorageError::Locked)?;
    promote_staged_secret(store, kc_slot, &staging, &secret, keychain)?;
    Ok(wallet)
}

fn add_staged_keychain_slot(
    wallet: &mut OpenedWallet,
    typed: &Password,
    kc_pwd: &Password,
    staging: &str,
    kc: &mut dyn KeychainBackend,
) -> Result<SlotId, StorageError> {
    let reauth = crate::unlock::Reauth::Password(typed);
    match wallet.add_password_slot(reauth, kc_pwd, kc_pwd, kc) {
        Ok(id) => Ok(id),
        Err(StorageError::KeyslotChange(err)) => {
            cleanup_staging_if_uncommitted(&err, staging, kc);
            Err(map_change_err(err))
        }
        Err(err) => {
            let _ = kc.delete(KeychainDomain::UnlockSecret, staging);
            Err(err)
        }
    }
}

fn create_store_or_cleanup(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    typed: &Password,
    retyped: &Password,
    staging: &str,
    keychain: &mut dyn KeychainBackend,
) -> Result<Store, StorageError> {
    let factors = [NewFactor::Password { typed, retyped }];
    match with_desktop_env(root, states, keychain, |env| {
        Store::create(
            env,
            &mut OsEntropy,
            Platform::Desktop,
            &NewSlot { factors: &factors },
        )
    }) {
        Ok(store) => Ok(store),
        Err(err) => {
            cleanup_staging_if_uncommitted(&err, staging, keychain);
            Err(map_change_err(err))
        }
    }
}

fn stage_unlock_secret(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
) -> Result<(String, Secret, Password), StorageError> {
    let staging = staging_account_for_dir(dir)?;
    let secret = draw_secret_32(OsEntropy::fill_bytes)?;
    let kc_pwd = secret_32_to_password(&secret)?;
    keychain.set(KeychainDomain::UnlockSecret, &staging, secret.as_bytes())?;
    Ok((staging, secret, kc_pwd))
}

fn promote_staged_secret(
    store: &Store,
    slot_id: SlotId,
    staging: &str,
    secret: &Secret,
    keychain: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    let promoted = pwslot_account(store.store_id(), slot_id);
    keychain.set(KeychainDomain::UnlockSecret, &promoted, secret.as_bytes())?;
    let _ = keychain.delete(KeychainDomain::UnlockSecret, staging);
    Ok(())
}

fn prepare_empty_or_cleanup(
    dir: &Path,
    staging: &str,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(HardenedRoot, WalletStates), StorageError> {
    match prepare_empty_dir(dir, keychain, now_unix) {
        Ok(parts) => Ok(parts),
        Err(err) => {
            let _ = keychain.delete(KeychainDomain::UnlockSecret, staging);
            Err(err)
        }
    }
}

fn cleanup_staging_if_uncommitted(
    err: &ChangeError,
    staging: &str,
    keychain: &mut dyn KeychainBackend,
) {
    if !matches!(
        err,
        ChangeError::Uncertain(_) | ChangeError::Damaged(_) | ChangeError::Cleanup(_)
    ) {
        let _ = keychain.delete(KeychainDomain::UnlockSecret, staging);
    }
}

fn prepare_empty_dir(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(HardenedRoot, WalletStates), StorageError> {
    let mut root = HardenedRoot::create_or_open(dir.to_path_buf())?;
    let (secs, day) = unix_to_clock(now_unix);
    let mut states = WalletStates::new(
        root.path().to_path_buf(),
        root.dir_fd(),
        root.dev_ino(),
        RekeyClock::at_rekey(secs, day),
    );
    let start_res = with_desktop_env(&mut root, &mut states, keychain, |env| {
        start(env, Platform::Desktop)
    })
    .map_err(StorageError::KeyslotStart)?;
    if matches!(start_res, Start::Keyring(_)) {
        return Err(StorageError::AlreadyExists);
    }
    Ok((root, states))
}
