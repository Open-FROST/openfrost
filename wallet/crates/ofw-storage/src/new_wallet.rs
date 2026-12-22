//! A wallet directory locked for creation under create's erase record, and the rollback that a
//! failed create runs.
//!
//! Create writes the record after its entry check, mode fix and backup exclusion, and deletes the
//! record as its last step. Before the record's `rename`, no record exists and a failure after the
//! lock only removes a made directory. From the record's `rename` through its `unlink`, failures
//! erase what create wrote under the record (except a failed record read after a failed record
//! write, which leaves the directory to the probe with `ErasePending`). A crash between the
//! record's `rename` and its `unlink` leaves the record, and the next erase finishes the rollback.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{NewFactor, NewSlot, Password, Platform, RekeyClock, SlotId, Store};

use crate::entropy::OsEntropy;
use crate::erase_owner::OwnedItems;
use crate::erase_record::{
    erase_pending, remove_create_record, write_erase_record, RemovalFailure,
};
use crate::keychain::KeychainBackend;
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{map_change_result, staging_account_for_dir, with_desktop_env};
use crate::wallet_erase::erase_entries;
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// What a rollback needs besides the directory lock.
struct Undo {
    /// The account of the folder's staging item.
    staging: String,
    /// Marks a directory that this create made, which the rollback removes.
    made: bool,
}

/// A locked, empty wallet directory that holds create's erase record and no store yet.
pub(crate) struct NewWallet {
    root: HardenedRoot,
    states: WalletStates,
    undo: Undo,
}

/// A committed new wallet whose create hasn't finished. The erase record still guards the wallet.
pub(crate) struct Draft {
    pub(crate) wallet: OpenedWallet,
    owned: Option<OwnedItems>,
    undo: Undo,
}

impl NewWallet {
    /// Makes or finds an empty directory and takes the lock. It then excludes the directory from
    /// Time Machine and writes create's erase record, before any secret exists. The exclusion
    /// comes first, so a found directory stays out of backups after any failure of the record.
    pub(crate) fn lock(
        dir: &Path,
        kc: &mut dyn KeychainBackend,
        now_unix: u64,
    ) -> Result<Self, StorageError> {
        let (mut root, made) = HardenedRoot::create_empty(dir.to_path_buf())?;
        root.apply_time_machine_exclusion();
        let staging = match staging_account_for_dir(root.path()) {
            Ok(staging) => staging,
            Err(err) => return Err(Undo::abandon(root, made, err)),
        };
        let states = first_states(&root, now_unix);
        let new = Self {
            root,
            states,
            undo: Undo { staging, made },
        };
        match write_erase_record(&new.root) {
            Ok(()) => Ok(new),
            Err(err) => Err(new.after_record_failure(err, kc)),
        }
    }

    /// Returns the account of the folder's staging item.
    pub(crate) fn staging(&self) -> &str {
        &self.undo.staging
    }

    /// Creates the store with one password slot, enrolled from two separate entries. A umask that
    /// cleared an owner bit of a new state folder or file returns `RestrictiveUmask`.
    pub(crate) fn create_store(
        &mut self,
        typed: &Password,
        retyped: &Password,
        kc: &mut dyn KeychainBackend,
    ) -> Result<Store, StorageError> {
        let factors = [NewFactor::Password { typed, retyped }];
        let first = NewSlot { factors: &factors };
        let created = with_desktop_env(&mut self.root, &mut self.states, kc, |env| {
            Store::create(env, &mut OsEntropy, Platform::Desktop, &first)
        });
        map_change_result(created, &mut self.root, &mut self.states)
    }

    /// Hands the committed store and the lock to a session. A rollback deletes the items of the
    /// keychain slot `kc_slot`.
    pub(crate) fn into_draft(self, store: Store, kc_slot: Option<SlotId>) -> Draft {
        let owned = kc_slot.map(|slot| OwnedItems::of_new_store(store.store_id(), slot));
        let wallet = OpenedWallet::from_parts(self.root, self.states, store);
        Draft {
            wallet,
            owned,
            undo: self.undo,
        }
    }

    /// Rolls back a create that failed before its store committed, and returns `err`.
    pub(crate) fn fail(self, err: StorageError, kc: &mut dyn KeychainBackend) -> StorageError {
        self.undo.roll_back(self.root, None, err, kc)
    }

    /// Answers a failed record write. A failure after the record's rename leaves the record, and
    /// the rollback runs under the record. Without the record, create wrote nothing else, so only
    /// a made directory goes. A failed read leaves the directory to the probe.
    fn after_record_failure(self, err: StorageError, kc: &mut dyn KeychainBackend) -> StorageError {
        match erase_pending(&self.root) {
            Ok(true) => self.fail(err, kc),
            Ok(false) => Undo::abandon(self.root, self.undo.made, err),
            Err(_) => StorageError::ErasePending,
        }
    }
}

impl Draft {
    /// Deletes create's erase record, last, and hands out the wallet once the deletion is durable.
    /// A failed unlink keeps the record, and the wallet rolls back under the record. A failed sync
    /// after the unlink changes nothing more and returns [`StorageError::CreateNotDurable`]. A
    /// power loss then leaves the record or the whole wallet, and the probe tells the two apart.
    pub(crate) fn finish(self, kc: &mut dyn KeychainBackend) -> Result<OpenedWallet, StorageError> {
        match remove_create_record(&self.wallet.root) {
            Ok(()) => Ok(self.wallet),
            Err(RemovalFailure::Kept(err)) => Err(self.fail(err, kc)),
            Err(RemovalFailure::NotDurable) => Err(StorageError::CreateNotDurable),
        }
    }

    /// Rolls back a committed new wallet, and returns `err`. The session that made the store
    /// proves ownership of its items.
    pub(crate) fn fail(self, err: StorageError, kc: &mut dyn KeychainBackend) -> StorageError {
        let Draft {
            wallet,
            owned,
            undo,
        } = self;
        undo.roll_back(wallet.into_root(), owned.as_ref(), err, kc)
    }
}

impl Undo {
    /// Erases what create wrote under its record, and then removes a directory that create made.
    /// A failed erase keeps the record, because the record goes last. Create then returns
    /// `ErasePending`, and the next erase finishes the rollback.
    fn roll_back(
        self,
        mut root: HardenedRoot,
        owned: Option<&OwnedItems>,
        err: StorageError,
        kc: &mut dyn KeychainBackend,
    ) -> StorageError {
        match erase_entries(&mut root, &self.staging, owned, kc) {
            Ok(()) => Undo::abandon(root, self.made, err),
            Err(_) => StorageError::ErasePending,
        }
    }

    /// Removes a directory that create made and that holds nothing of create's, and returns `err`.
    fn abandon(root: HardenedRoot, made: bool, err: StorageError) -> StorageError {
        if made {
            let _ = root.remove_locked_dir();
        }
        err
    }
}

/// Makes the state handle of a new wallet, whose re-key clock starts at `now_unix`.
fn first_states(root: &HardenedRoot, now_unix: u64) -> WalletStates {
    let (secs, day) = unix_to_clock(now_unix);
    let (path, fd, dev_ino) = (root.path().to_path_buf(), root.dir_fd(), root.dev_ino());
    WalletStates::new(path, fd, dev_ino, RekeyClock::at_rekey(secs, day))
}
