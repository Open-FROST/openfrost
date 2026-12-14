//! Wallet creation flows (`CreateAuth::{Keychain, Password, KeychainWithPasswordFallback}`).

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{ChangeError, Password, SlotId};

use crate::dir_origin::DirOrigin;
use crate::dir_registry::{register, Folder};
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::keychain_enroll::{promote_verified, stage_unlock_secret};
use crate::new_wallet::{rollback_new_wallet, NewWallet, Rollback};
use crate::unlock::{map_change_err, CreateAuth, Reauth};
use crate::wallet_session::OpenedWallet;
use crate::{Incomplete, KeychainError, StorageError};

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

fn create_password_only(
    dir: &Path,
    typed: &Password,
    retyped: &Password,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    typed.validate()?;
    retyped.validate()?;
    let mut new = NewWallet::lock(dir, kc, now_unix)?;
    let issue = clear_stale_staging(&new.folder, kc);
    match new.create_store(typed, retyped, kc) {
        Ok(store) => {
            let registered = register(kc, store.store_id(), &new.folder);
            let mut wallet = new.into_wallet(store).0;
            wallet.keychain_issue = issue.or(registered);
            Ok(wallet)
        }
        Err(err) => {
            new.abandon(&err, None, kc);
            Err(create_error(err))
        }
    }
}

/// Maps a `Store::create` failure. `Damaged` and `Cleanup` follow the commit, so the wallet
/// exists and create reports the wallet as incomplete.
fn create_error(err: ChangeError) -> StorageError {
    match err {
        ChangeError::Damaged(_) | ChangeError::Cleanup(_) => {
            StorageError::CreatedIncomplete(Incomplete::Commit(err))
        }
        other => map_change_err(other),
    }
}

/// Deletes a crashed create's staging item and returns a failed deletion, which the new wallet
/// reports through [`OpenedWallet::keychain_cleanup_issue`]. The next verified open retries.
fn clear_stale_staging(
    folder: &Folder,
    keychain: &mut dyn KeychainBackend,
) -> Option<KeychainError> {
    if !keychain.supports_floor() {
        return None;
    }
    let staging = folder.staging_account();
    keychain
        .delete(KeychainDomain::UnlockSecret, &staging)
        .err()
}

fn create_keychain_core(
    dir: &Path,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(OpenedWallet, SlotId, DirOrigin), StorageError> {
    require_keychain_backend(kc)?;
    let mut new = NewWallet::lock(dir, kc, now_unix)?;
    let staged = match stage_unlock_secret(&new.folder, kc) {
        Ok(staged) => staged,
        Err(err) => {
            let _ = new.origin.restore(new.root);
            return Err(err);
        }
    };
    let store = match new.create_store(&staged.typed, &staged.retyped, kc) {
        Ok(store) => store,
        Err(err) => {
            new.abandon(&err, Some(&staged.account), kc);
            return Err(create_error(err));
        }
    };
    let registered = register(kc, store.store_id(), &new.folder);
    let kc_slot = store.slot_ids()[0];
    let promoted = pwslot_account(store.store_id(), kc_slot);
    let issue = promote_verified(kc, &promoted, &staged.account, &staged.secret)
        .map_err(|err| StorageError::CreatedIncomplete(Incomplete::KeychainItem(err)))?;
    let (mut wallet, origin) = new.into_wallet(store);
    wallet.keychain_issue = registered.or(issue);
    Ok((wallet, kc_slot, origin))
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
    let (mut wallet, kc_slot, origin) = create_keychain_core(dir, keychain, now_unix)?;
    match wallet.add_password_slot(Reauth::Keychain, typed, retyped, keychain) {
        Ok(_) => Ok(wallet),
        Err(err) if is_uncommitted_add(&err) => Err(
            match rollback_new_wallet(wallet, kc_slot, origin, keychain) {
                Rollback::Erased => err,
                Rollback::Kept => incomplete(Incomplete::FallbackPassword),
                Rollback::Pending => StorageError::ErasePending,
            },
        ),
        Err(err) => Err(fallback_error(err)),
    }
}

fn incomplete(part: Incomplete) -> StorageError {
    StorageError::CreatedIncomplete(part)
}

/// Maps a failed password addition that keeps the committed keychain wallet. `Damaged` and
/// `Cleanup` follow the addition's commit, and `Uncertain` leaves the commit unknown. Every
/// other failure came before the commit.
fn fallback_error(err: StorageError) -> StorageError {
    match err {
        StorageError::KeyslotChange(
            change @ (ChangeError::Damaged(_) | ChangeError::Cleanup(_)),
        ) => incomplete(Incomplete::FallbackCommitted(change)),
        StorageError::KeyslotChange(change @ ChangeError::Uncertain(_)) => {
            incomplete(Incomplete::FallbackUnconfirmed(change))
        }
        _ => incomplete(Incomplete::FallbackPassword),
    }
}

/// `Store::add` refused before enrolling or rolled back under a passing owner guard, so this
/// session still owns the new store. Any other failure keeps the committed keychain wallet.
fn is_uncommitted_add(err: &StorageError) -> bool {
    matches!(
        err,
        StorageError::Password(_)
            | StorageError::KeyslotChange(
                ChangeError::InvalidSlot(_) | ChangeError::NotCommitted(_)
            )
    )
}
