//! Unlocked [`OpenedWallet`] session metadata, monthly re-key and password slot management.

#![forbid(unsafe_code)]

use std::fmt;

use ofw_keyslot::{
    CleanupError, NewFactor, NewSlot, Password, Rekey, RekeyClock, SlotId, Store, StoreId,
};

use crate::entropy::OsEntropy;
use crate::keychain::KeychainBackend;
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    map_change_err, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env, Reauth,
};
use crate::unlock_ops::reauth_store;
use crate::{BackupWarning, KeychainError, StorageError};

/// Live unlocked desktop wallet handle holding the directory lock, keyslot session and sealed state.
pub struct OpenedWallet {
    pub(crate) root: HardenedRoot,
    pub(crate) states: WalletStates,
    pub(crate) store: Option<Store>,
    pub(crate) store_id: StoreId,
    pub(crate) generation: u64,
    pub(crate) state_gen: u64,
    pub(crate) slot_ids: Vec<SlotId>,
    pub(crate) cleanup_issue: Option<CleanupError>,
    pub(crate) keychain_issue: Option<KeychainError>,
}

impl fmt::Debug for OpenedWallet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedWallet")
            .field("store_id", &self.store_id)
            .field("generation", &self.generation)
            .field("state_gen", &self.state_gen)
            .field("locked", &self.is_locked())
            .field("poisoned", &self.is_poisoned())
            .finish()
    }
}

impl OpenedWallet {
    pub(crate) fn from_parts(root: HardenedRoot, states: WalletStates, store: Store) -> Self {
        let store_id = store.store_id();
        let generation = store.generation();
        let state_gen = store.state_gen();
        let slot_ids = store.slot_ids();
        let cleanup_issue = store.cleanup_issue();
        Self {
            root,
            states,
            store: Some(store),
            store_id,
            generation,
            state_gen,
            slot_ids,
            cleanup_issue,
            keychain_issue: None,
        }
    }

    /// Copies the store's metadata after a change, then drops a store that locked. A change can
    /// commit and lock in its cleanup step, and the committed metadata must still show.
    pub(crate) fn sync_after_change(&mut self) {
        if let Some(store) = &self.store {
            self.generation = store.generation();
            self.state_gen = store.state_gen();
            self.slot_ids = store.slot_ids();
            self.cleanup_issue = store.cleanup_issue();
            if store.is_locked() {
                self.lock();
            }
        }
    }

    /// Returns the store identifier.
    pub fn store_id(&self) -> StoreId {
        self.store_id
    }

    /// Returns the current keyring generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the active sealed state directory generation.
    pub fn state_gen(&self) -> u64 {
        self.state_gen
    }

    /// Returns the slot identifiers in canonical keyring order.
    pub fn slot_ids(&self) -> Vec<SlotId> {
        self.slot_ids.clone()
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

    /// Runs an automatic monthly re-key when due at `now_unix`, returning whether a rotation ran.
    pub fn run_monthly_rekey(
        &mut self,
        keychain: &mut dyn KeychainBackend,
        now_unix: u64,
    ) -> Result<bool, StorageError> {
        self.require_writable()?;
        if !self.is_rekey_due(now_unix) {
            return Ok(false);
        }
        let (secs, day) = unix_to_clock(now_unix);
        self.states
            .set_pending_rekey_clock(Some(RekeyClock::at_rekey(secs, day)));
        let store = self.store.as_mut().ok_or(StorageError::Locked)?;
        let res = with_desktop_env(&mut self.root, &mut self.states, keychain, |env| {
            store.rekey(env, &mut OsEntropy, Rekey::Monthly)
        });
        self.states.set_pending_rekey_clock(None);
        self.sync_after_change();
        res.map_err(map_change_err)?;
        Ok(true)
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
                self.sync_after_change();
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
        self.sync_after_change();
        res.map_err(map_change_err)
    }

    fn finish_replace(&mut self, committed: bool, kc: &mut dyn KeychainBackend) {
        self.states.set_pending_rekey_clock(None);
        self.sync_after_change();
        if committed && !self.is_locked() {
            if let Ok(staging) = staging_account_for_dir(self.root.path()) {
                let issue = sweep_orphan_unlock_items(self.store_id, &self.slot_ids, &staging, kc);
                self.keychain_issue = issue;
            }
        }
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
        self.finish_replace(res.is_ok(), keychain);
        res.map_err(map_change_err)
    }
}
