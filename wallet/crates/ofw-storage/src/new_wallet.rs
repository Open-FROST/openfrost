//! A wallet directory locked for creation, and the rules that undo a failed create.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    start, ChangeError, NewFactor, NewSlot, Password, Platform, RekeyClock, SlotId, Start, Store,
};

use crate::dir_origin::DirOrigin;
use crate::dir_registry::Folder;
use crate::entropy::OsEntropy;
use crate::erase_owner::OwnedItems;
use crate::erase_record::{write_erase_record, RecordWriteError};
use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::with_desktop_env;
use crate::wallet_erase::erase_entries;
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// A locked, empty wallet directory that no store has committed to yet.
pub(crate) struct NewWallet {
    pub(crate) root: HardenedRoot,
    states: WalletStates,
    pub(crate) origin: DirOrigin,
    /// The folder's name in the keychain, for its staging item and its registration.
    pub(crate) folder: Folder,
}

impl NewWallet {
    /// Locks an empty directory, excludes the directory from Time Machine and lets `start` sweep
    /// an interrupted create's leftovers. The exclusion comes first, so leftovers that a failed
    /// sweep keeps stay out of backups.
    pub(crate) fn lock(
        dir: &Path,
        kc: &mut dyn KeychainBackend,
        now_unix: u64,
    ) -> Result<Self, StorageError> {
        let (mut root, mut origin) = HardenedRoot::create_empty(dir.to_path_buf())?;
        let added = root.apply_time_machine_exclusion();
        origin.note_exclusion(added);
        let mut states = first_states(&root, now_unix);
        let prepared = (Folder::of(root.path()))
            .and_then(|folder| sweep_leftovers(&mut root, &mut states, kc).map(|()| folder));
        let folder = match prepared {
            Ok(folder) => folder,
            Err(StorageError::AlreadyExists) => return Err(StorageError::AlreadyExists),
            Err(err) => {
                let _ = origin.restore(root);
                return Err(err);
            }
        };
        Ok(Self {
            root,
            states,
            origin,
            folder,
        })
    }

    /// Creates the store with one password slot, enrolled from two separate entries.
    pub(crate) fn create_store(
        &mut self,
        typed: &Password,
        retyped: &Password,
        kc: &mut dyn KeychainBackend,
    ) -> Result<Store, ChangeError> {
        let factors = [NewFactor::Password { typed, retyped }];
        let first = NewSlot { factors: &factors };
        with_desktop_env(&mut self.root, &mut self.states, kc, |env| {
            Store::create(env, &mut OsEntropy, Platform::Desktop, &first)
        })
    }

    /// Hands the committed store and the directory lock to a wallet session.
    pub(crate) fn into_wallet(self, store: Store) -> (OpenedWallet, DirOrigin) {
        let wallet = OpenedWallet::from_parts(self.root, self.states, store);
        (wallet, self.origin)
    }

    /// Undoes a failed `Store::create`. It never wipes a file, because `ofw-keyslot` already
    /// rolled back what it made, or refused because it couldn't prove that this session owns
    /// the directory. The restore checks the disk, because `ofw-keyslot` reports a rolled-back
    /// create even when a wipe of that rollback failed.
    pub(crate) fn abandon(
        self,
        err: &ChangeError,
        staging: Option<&str>,
        kc: &mut dyn KeychainBackend,
    ) {
        if may_have_committed(err) {
            return;
        }
        if let Some(account) = staging {
            let _ = kc.delete(KeychainDomain::UnlockSecret, account);
        }
        let _ = self.origin.restore(self.root);
    }
}

/// Makes the state handle of a new wallet, whose re-key clock starts at `now_unix`.
fn first_states(root: &HardenedRoot, now_unix: u64) -> WalletStates {
    let (secs, day) = unix_to_clock(now_unix);
    let (path, fd, dev_ino) = (root.path().to_path_buf(), root.dir_fd(), root.dev_ino());
    WalletStates::new(path, fd, dev_ino, RekeyClock::at_rekey(secs, day))
}

/// Lets `start` sweep an interrupted create's leftovers. A keyring that appeared since the entry
/// check refuses the create.
fn sweep_leftovers(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    kc: &mut dyn KeychainBackend,
) -> Result<(), StorageError> {
    let started = with_desktop_env(root, states, kc, |env| start(env, Platform::Desktop));
    match started.map_err(StorageError::KeyslotStart)? {
        Start::Empty => Ok(()),
        Start::Keyring(_) => Err(StorageError::AlreadyExists),
    }
}

/// The store may exist, so every file stays, and so does the staging item, which may then hold
/// the only copy of the keychain secret.
fn may_have_committed(err: &ChangeError) -> bool {
    matches!(
        err,
        ChangeError::Uncertain(_) | ChangeError::Damaged(_) | ChangeError::Cleanup(_)
    )
}

/// The outcome of a new wallet's rollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rollback {
    /// The rollback erased the new wallet and removed its record.
    Erased,
    /// The record never reached the directory, so the whole wallet stays.
    Kept,
    /// The record exists, and the erase didn't finish. The next erase finishes the rollback.
    Pending,
}

/// Erases a new wallet whose fallback enrollment failed while this session still owned the store.
///
/// The erase runs under the erase record, so an interruption leaves an erase that
/// [`crate::erase_wallet`] finishes. The store never reached the caller, so its floor item goes
/// too, before the live item that proves ownership. Once the record is gone, the directory gets
/// back its prior state. A resumed erase keeps the floor item and leaves the directory at `0700`.
pub(crate) fn rollback_new_wallet(
    wallet: OpenedWallet,
    kc_slot: SlotId,
    origin: DirOrigin,
    kc: &mut dyn KeychainBackend,
) -> Rollback {
    let store_id = wallet.store_id();
    let mut root = wallet.into_root();
    match write_erase_record(&root) {
        Ok(()) => {}
        Err(RecordWriteError::Unpublished(_)) => return Rollback::Kept,
        Err(RecordWriteError::Published(_)) => return Rollback::Pending,
    }
    let erased = Folder::of(root.path()).and_then(|folder| {
        let owned = OwnedItems::of_new_store(store_id, kc_slot, &folder, kc)?;
        erase_entries(&mut root, &folder, Some(&owned), kc)
    });
    if erased.is_err() {
        return Rollback::Pending;
    }
    let _ = origin.restore(root);
    Rollback::Erased
}
