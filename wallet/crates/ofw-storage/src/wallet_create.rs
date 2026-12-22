//! Wallet creation flows (`CreateAuth::{Keychain, Password, KeychainWithPasswordFallback}`).
//!
//! Create writes its erase record after checking the directory, tightening its mode and setting
//! the backup exclusion, and deletes the record as its last step. Before the record's `rename`, a
//! failure leaves no record and removes a made directory after the lock. From the record's `rename`
//! through its `unlink`, failures roll back under the record, except that a failed record write
//! followed by a failed record read skips rollback, leaves the folder (possibly without a record,
//! holding at most `erase.tmp`) and returns `ErasePending` for `probe_wallet` to pick the next
//! call. A failed sync after the record's `unlink` returns `CreateNotDurable` and leaves the whole
//! new wallet to the probe.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::Password;

use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::keychain_enroll::{promote_verified, stage_unlock_secret, verify_live};
use crate::new_wallet::{Draft, NewWallet};
use crate::unlock::{CreateAuth, Reauth};
use crate::wallet_session::OpenedWallet;
use crate::{KeychainError, StorageError};

/// Creates a brand-new desktop wallet at `dir` sealed under an `ofw-keyslot` format 1 keyring.
///
/// An error other than [`StorageError::CreateNotDurable`] leaves no wallet, or returns
/// [`StorageError::ErasePending`] when create's record stays (or when a failed record write is
/// followed by a failed record read, leaving the folder with at most `erase.tmp`). After
/// `ErasePending` or `CreateNotDurable`, the app probes the folder with [`crate::probe_wallet`] to
/// pick the next call.
pub fn create_wallet(
    dir: &Path,
    auth: CreateAuth<'_>,
    keychain: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    match auth {
        CreateAuth::Keychain => create_keychain(dir, None, keychain, now_unix),
        CreateAuth::Password { typed, retyped } => {
            create_password_only(dir, typed, retyped, keychain, now_unix)
        }
        CreateAuth::KeychainWithPasswordFallback { typed, retyped } => {
            typed.validate()?;
            retyped.validate()?;
            create_keychain(dir, Some((typed, retyped)), keychain, now_unix)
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
    let issue = clear_stale_staging(new.staging(), kc);
    let store = match new.create_store(typed, retyped, kc) {
        Ok(store) => store,
        Err(err) => return Err(new.fail(err, kc)),
    };
    let mut draft = new.into_draft(store, None);
    draft.wallet.keychain_issue = issue;
    draft.finish(kc)
}

/// Deletes a crashed create's staging item and returns a failed deletion, which the new wallet
/// reports through [`OpenedWallet::keychain_cleanup_issue`]. The next verified open retries.
fn clear_stale_staging(staging: &str, keychain: &mut dyn KeychainBackend) -> Option<KeychainError> {
    if !keychain.supports_floor() {
        return None;
    }
    keychain.delete(KeychainDomain::UnlockSecret, staging).err()
}

/// Creates a keychain wallet and promotes its secret, and leaves the erase record for the caller's
/// last step.
fn create_keychain_draft(
    dir: &Path,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<(Draft, String, ofw_secret::Secret), StorageError> {
    require_keychain_backend(kc)?;
    let mut new = NewWallet::lock(dir, kc, now_unix)?;
    let staged = match stage_unlock_secret(new.staging().to_owned(), kc) {
        Ok(staged) => staged,
        Err(err) => return Err(new.fail(err, kc)),
    };
    let store = match new.create_store(&staged.typed, &staged.retyped, kc) {
        Ok(store) => store,
        Err(err) => return Err(new.fail(err, kc)),
    };
    let kc_slot = store.slot_ids()[0];
    let promoted = pwslot_account(store.store_id(), kc_slot);
    let mut draft = new.into_draft(store, Some(kc_slot));
    match promote_verified(kc, &promoted, &staged.account, &staged.secret) {
        Ok(issue) => draft.wallet.keychain_issue = issue,
        Err(err) => return Err(draft.fail(StorageError::Keychain(err), kc)),
    }
    Ok((draft, promoted, staged.secret))
}

/// Recheck the live item after staging cleanup and any fallback enrollment. This is the
/// last point where a mismatch can still roll back under the record.
fn create_keychain(
    dir: &Path,
    fallback: Option<(&Password, &Password)>,
    kc: &mut dyn KeychainBackend,
    now_unix: u64,
) -> Result<OpenedWallet, StorageError> {
    let (mut draft, account, secret) = create_keychain_draft(dir, kc, now_unix)?;
    if let Some((typed, retyped)) = fallback {
        if let Err(err) = draft
            .wallet
            .add_password_slot(Reauth::Keychain, typed, retyped, kc)
        {
            return Err(draft.fail(err, kc));
        }
    }
    if let Err(err) = verify_live(kc, &account, &secret) {
        return Err(draft.fail(StorageError::Keychain(err), kc));
    }
    draft.finish(kc)
}
