//! Unlocked [`OpenedWallet`] session metadata and password slot management.

#![forbid(unsafe_code)]

use std::fmt;

use ofw_keyslot::{
    ChangeError, CleanupError, MissingFloor, NewFactor, NewSlot, Password, RekeyClock, SlotId,
    Store, StoreId,
};

use crate::entropy::OsEntropy;
use crate::floor_settle::settle_floor;
use crate::keychain::KeychainBackend;
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    map_change_result, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env, Reauth,
};
use crate::unlock_ops::reauth_store;
use crate::{BackupWarning, KeychainError, StorageError};

/// Live unlocked desktop wallet handle holding the directory lock, keyslot session and sealed state.
///
/// Desktop storage re-keys only on an explicit change, such as a password replacement. Automatic
/// monthly re-keys stay on the phone, so a session offers no automatic re-key.
///
/// ```compile_fail
/// fn rekey(w: &mut ofw_storage::OpenedWallet, kc: &mut dyn ofw_storage::KeychainBackend) {
///     let _ = w.run_monthly_rekey(kc, 0);
/// }
/// ```
///
/// ```compile_fail
/// fn due(w: &ofw_storage::OpenedWallet) -> bool {
///     w.is_rekey_due(0)
/// }
/// ```
///
/// External callers save wallet snapshots through [`Self::wallet_store`], not a raw byte setter,
/// so the folder keeps its wallet identity check.
///
/// ```compile_fail
/// fn raw_save(w: &mut ofw_storage::OpenedWallet) {
///     let _ = w.save_snapshot(&[], 0);
/// }
/// ```
pub struct OpenedWallet {
    pub(crate) root: HardenedRoot,
    pub(crate) states: WalletStates,
    pub(crate) store: Option<Store>,
    pub(crate) store_id: StoreId,
    /// Holds `None` once a change may have committed without this session seeing the result.
    meta: Option<StoreMeta>,
    pub(crate) cleanup_issue: Option<CleanupError>,
    pub(crate) keychain_issue: Option<KeychainError>,
}

/// This record holds the store's generations and slots from the session's last view of the store.
#[derive(Clone, Debug)]
struct StoreMeta {
    generation: u64,
    state_gen: u64,
    slot_ids: Vec<SlotId>,
}

impl StoreMeta {
    fn of(store: &Store) -> Self {
        Self {
            generation: store.generation(),
            state_gen: store.state_gen(),
            slot_ids: store.slot_ids(),
        }
    }
}

impl fmt::Debug for OpenedWallet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedWallet")
            .field("store_id", &self.store_id)
            .field("generation", &self.generation())
            .field("state_gen", &self.state_gen())
            .field("locked", &self.is_locked())
            .field("poisoned", &self.is_poisoned())
            .finish()
    }
}

impl OpenedWallet {
    pub(crate) fn from_parts(root: HardenedRoot, states: WalletStates, store: Store) -> Self {
        Self {
            root,
            states,
            store_id: store.store_id(),
            meta: Some(StoreMeta::of(&store)),
            cleanup_issue: store.cleanup_issue(),
            store: Some(store),
            keychain_issue: None,
        }
    }

    /// Copies the store's metadata after a change, then drops a store that locked. A change can
    /// commit and lock in its cleanup step, and the committed metadata must still show. After
    /// `failed`, a `Damaged` or `Uncertain` change, the store keeps its old metadata although
    /// the commit may have happened, so the session forgets its metadata. A `Cleanup` failure
    /// locks the session, as every failed step 7 locks the store.
    pub(crate) fn sync_after_change(&mut self, failed: Option<&ChangeError>) {
        let Some(store) = &self.store else {
            return;
        };
        let unknown = matches!(
            failed,
            Some(ChangeError::Damaged(_) | ChangeError::Uncertain(_))
        );
        if unknown {
            self.meta = None;
        } else if self.meta.is_some() {
            self.meta = Some(StoreMeta::of(store));
        }
        self.cleanup_issue = store.cleanup_issue();
        if store.is_locked() || matches!(failed, Some(ChangeError::Cleanup(_))) {
            self.lock();
        }
    }

    /// Checks the floor once more after a change committed. Another copy can commit a newer
    /// generation meanwhile, and the session then holds a stale copy of the store.
    fn settle_after_change(&self, kc: &mut dyn KeychainBackend) -> Result<(), ChangeError> {
        let Some(store) = self.store.as_ref().filter(|store| !store.is_locked()) else {
            return Ok(());
        };
        let settled = settle_floor(
            kc,
            &store.store_id(),
            store.generation(),
            MissingFloor::Accept,
        );
        settled.map_err(|err| ChangeError::Cleanup(err.cleanup_issue()))
    }

    /// Returns the store identifier.
    pub fn store_id(&self) -> StoreId {
        self.store_id
    }

    /// Returns the current keyring generation. Returns `None` after a change that may have
    /// committed without this session seeing the result. Reopen the wallet to learn the generation.
    pub fn generation(&self) -> Option<u64> {
        self.meta.as_ref().map(|meta| meta.generation)
    }

    /// Returns the active sealed state directory generation, or `None` as for [`Self::generation`].
    pub fn state_gen(&self) -> Option<u64> {
        self.meta.as_ref().map(|meta| meta.state_gen)
    }

    /// Returns the slot identifiers in canonical keyring order, or `None` as for
    /// [`Self::generation`].
    pub fn slot_ids(&self) -> Option<Vec<SlotId>> {
        self.meta.as_ref().map(|meta| meta.slot_ids.clone())
    }

    /// Returns whether this wallet session is locked and its secrets have been wiped.
    pub fn is_locked(&self) -> bool {
        self.store.as_ref().is_none_or(Store::is_locked)
    }

    /// Returns whether a post-rename directory sync failed and blocked further writes.
    pub fn is_poisoned(&self) -> bool {
        self.states.is_poisoned()
    }

    /// Returns any non-fatal housekeeping cleanup error left over from opening.
    pub fn cleanup_issue(&self) -> Option<CleanupError> {
        self.cleanup_issue
    }

    /// Returns the first keychain failure of the unlock-item cleanup after create, the last open or
    /// the last slot replacement. The wallet works, the app warns the user, and the next open's
    /// sweep tries again.
    pub fn keychain_cleanup_issue(&self) -> Option<KeychainError> {
        self.keychain_issue
    }

    /// Returns any non-fatal backup exclusion warning observed while opening the directory.
    pub fn backup_warning(&self) -> Option<BackupWarning> {
        self.root.backup_warning()
    }

    fn reauth_for_change(
        &mut self,
        reauth: Reauth<'_>,
        keychain: &mut dyn KeychainBackend,
    ) -> Result<ofw_keyslot::Fresh, StorageError> {
        let store = self.store.as_mut().ok_or(StorageError::Locked)?;
        match reauth_store(store, &mut self.root, &mut self.states, reauth, keychain) {
            Ok(fresh) => Ok(fresh),
            Err(err) => {
                self.states.set_pending_rekey_clock(None);
                self.sync_after_change(None);
                Err(err)
            }
        }
    }

    /// Enrolls a new user password slot wrapping the same master key after fresh re-auth.
    pub fn add_password_slot(
        &mut self,
        reauth: Reauth<'_>,
        typed: &Password,
        retyped: &Password,
        keychain: &mut dyn KeychainBackend,
    ) -> Result<SlotId, StorageError> {
        self.require_writable()?;
        let fresh = self.reauth_for_change(reauth, keychain)?;
        let factors = [NewFactor::Password { typed, retyped }];
        let store = self.store.as_mut().ok_or(StorageError::Locked)?;
        let res = with_desktop_env(&mut self.root, &mut self.states, keychain, |env| {
            store.add(env, &mut OsEntropy, fresh, &NewSlot { factors: &factors })
        });
        let res = res.and_then(|slot| self.settle_after_change(keychain).map(|()| slot));
        self.sync_after_change(res.as_ref().err());
        map_change_result(res, &mut self.root, &mut self.states)
    }

    fn finish_replace(&mut self, failed: Option<&ChangeError>, kc: &mut dyn KeychainBackend) {
        self.states.set_pending_rekey_clock(None);
        self.sync_after_change(failed);
        if failed.is_some() || self.is_locked() {
            return;
        }
        let (Some(meta), Ok(staging)) = (&self.meta, staging_account_for_dir(self.root.path()))
        else {
            return;
        };
        let issue = sweep_orphan_unlock_items(self.store_id, &meta.slot_ids, &staging, kc);
        self.keychain_issue = issue;
    }

    /// Replaces `old_slot` with a new user password slot in one atomic re-key commit.
    pub fn replace_password_slot(
        &mut self,
        reauth: Reauth<'_>,
        old_slot: SlotId,
        typed: &Password,
        retyped: &Password,
        keychain: &mut dyn KeychainBackend,
        now_unix: u64,
    ) -> Result<SlotId, StorageError> {
        self.require_writable()?;
        let (secs, day) = unix_to_clock(now_unix);
        let clock = RekeyClock::at_rekey(secs, day);
        self.states.set_pending_rekey_clock(Some(clock));
        let fresh = self.reauth_for_change(reauth, keychain)?;
        let factors = [NewFactor::Password { typed, retyped }];
        let store = self.store.as_mut().ok_or(StorageError::Locked)?;
        let res = with_desktop_env(&mut self.root, &mut self.states, keychain, |env| {
            store.replace(
                env,
                &mut OsEntropy,
                fresh,
                old_slot,
                &NewSlot { factors: &factors },
            )
        });
        let res = res.and_then(|slot| self.settle_after_change(keychain).map(|()| slot));
        self.finish_replace(res.as_ref().err(), keychain);
        map_change_result(res, &mut self.root, &mut self.states)
    }
}
