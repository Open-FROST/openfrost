//! Wallet creation flows (`CreateAuth::{Keychain, Password, KeychainWithPasswordFallback}`).

#![forbid(unsafe_code)]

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
use crate::unlock::{
    map_change_err, secret_32_to_password, staging_account_for_dir, with_desktop_env, CreateAuth,
};
use crate::wallet_session::OpenedWallet;
use crate::{KeychainError, StorageError};

/// Creates a brand-new desktop wallet at `dir` sealed under an `ofw-keyslot` format 1 keyring.
pub fn create_wallet(
    dir: &Path,
    auth: CreateAuth<'_>,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    match auth {
        CreateAuth::Keychain => create_keychain_core(dir, keychain, now_unix).map(|(w, _, _)| w),
        CreateAuth::Password { typed, retyped } => {
            create_password_only(dir, typed, retyped, keychain, now_unix)
        }
        CreateAuth::KeychainWithPasswordFallback { typed, retyped } => {
            create_keychain_with_fallback(dir, typed, retyped, keychain, now_unix)
        }
    }
}

fn require_keychain_backend(kc: &dyn KeychainBackend) -> Result<(), StorageError> {
    kc.supports_floor()
        .then_some(())
        .ok_or(StorageError::Keychain(KeychainError::Unavailable))
}

fn is_uncertain_change(err: &ChangeError) -> bool {
    matches!(
        err,
        ChangeError::Uncertain(_) | ChangeError::Damaged(_) | ChangeError::Cleanup(_)
    )
}

fn create_store_with_password(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    typed: &Password,
    retyped: &Password,
    kc: &mut dyn KeychainBackend,
) -> Result<Store, ChangeError> {
    let factors = [NewFactor::Password { typed, retyped }];
    with_desktop_env(root, states, kc, |env| {
        Store::create(
            env,
            &mut OsEntropy,
            Platform::Desktop,
            &NewSlot { factors: &factors },
        )
    })
}

fn create_password_only(
    dir: &Path,
    typed: &Password,
    retyped: &Password,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    typed.validate()?;
    retyped.validate()?;
    let (mut root, mut states, created) = lock_empty_dir(dir, kc, now_unix)?;
    clear_stale_staging(root.path(), kc);
    root.apply_time_machine_exclusion();
    match create_store_with_password(&mut root, &mut states, typed, retyped, kc) {
        Ok(store) => Ok(OpenedWallet::from_parts(root, states, store)),
        Err(err) => {
            if !is_uncertain_change(&err) && created {
                root.remove_empty_created();
            }
            Err(map_change_err(err))
        }
    }
}

fn clear_stale_staging(canon_dir: &Path, keychain: &mut dyn KeychainBackend) {
    if keychain.supports_floor() {
        if let Ok(staging) = staging_account_for_dir(canon_dir) {
            let _ = keychain.delete(KeychainDomain::UnlockSecret, &staging);
        }
    }
}

fn create_keychain_core(
    dir: &Path,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(OpenedWallet, SlotId, bool), StorageError> {
    require_keychain_backend(kc)?;
    let (mut root, mut states, created) = lock_empty_dir(dir, kc, now_unix)?;
    let (staging, secret, kc_pwd) = stage_or_cleanup(&mut root, created, kc)?;
    root.apply_time_machine_exclusion();
    let store = match create_store_with_password(&mut root, &mut states, &kc_pwd, &kc_pwd, kc) {
        Ok(store) => store,
        Err(err) => {
            cleanup_failed_create(root, &staging, created, &err, kc);
            return Err(map_change_err(err));
        }
    };
    let kc_slot = store.slot_ids()[0];
    promote_staged_secret(&store, kc_slot, &staging, &secret, kc)?;
    let wallet = OpenedWallet::from_parts(root, states, store);
    Ok((wallet, kc_slot, created))
}

fn cleanup_failed_create(
    mut root: HardenedRoot,
    staging: &str,
    created: bool,
    err: &ChangeError,
    kc: &mut dyn KeychainBackend,
) {
    if !is_uncertain_change(err) {
        let _ = kc.delete(KeychainDomain::UnlockSecret, staging);
        if created {
            let _ = root.erase_wallet_entries_only();
            root.remove_empty_created();
        }
    }
}

fn stage_or_cleanup(
    root: &mut HardenedRoot,
    created: bool,
    kc: &mut dyn KeychainBackend,
) -> Result<(String, Secret, Password), StorageError> {
    match stage_unlock_secret(root.path(), kc) {
        Ok(staged) => Ok(staged),
        Err(err) => {
            if created && root.verify_root_identity("cleanup_dir").is_ok() {
                let _ = std::fs::remove_dir(root.path());
                let _ = crate::fs_open::sync_parent_dir(root.path());
            }
            Err(err)
        }
    }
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
    require_keychain_backend(keychain)?;
    let (mut wallet, kc_slot, created) = create_keychain_core(dir, keychain, now_unix)?;
    match wallet.add_password_slot(crate::unlock::Reauth::Keychain, typed, retyped, keychain) {
        Ok(_) => Ok(wallet),
        Err(err) => {
            let keep_committed = matches!(
                err,
                StorageError::KeyslotChange(ref ce) if is_uncertain_change(ce)
            );
            if !keep_committed {
                rollback_new_wallet(wallet, kc_slot, created, keychain);
            }
            Err(err)
        }
    }
}

fn rollback_new_wallet(
    mut wallet: OpenedWallet,
    kc_slot: SlotId,
    created_dir: bool,
    kc: &mut dyn KeychainBackend,
) {
    let store_id = wallet.store_id();
    wallet.lock();
    let _ = kc.delete(
        KeychainDomain::UnlockSecret,
        &pwslot_account(store_id, kc_slot),
    );
    if let Ok(staging) = staging_account_for_dir(wallet.root.path()) {
        let _ = kc.delete(KeychainDomain::UnlockSecret, &staging);
    }
    if created_dir {
        let _ = wallet.root.erase_locked_dir();
    } else {
        let _ = wallet.root.erase_wallet_entries_only();
    }
}

fn stage_unlock_secret(
    canon_dir: &Path,
    keychain: &mut dyn KeychainBackend,
) -> Result<(String, Secret, Password), StorageError> {
    let staging = staging_account_for_dir(canon_dir)?;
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

fn lock_empty_dir(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(HardenedRoot, WalletStates, bool), StorageError> {
    let (mut root, created) = HardenedRoot::create_empty(dir.to_path_buf())?;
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
    .map_err(StorageError::KeyslotStart);
    match start_res {
        Ok(Start::Empty) => Ok((root, states, created)),
        Ok(Start::Keyring(_)) => Err(StorageError::AlreadyExists),
        Err(err) => {
            if created {
                root.remove_empty_created();
            }
            Err(err)
        }
    }
}
