//! A wallet directory locked for creation, and the rules that undo a failed create.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    start, ChangeError, NewFactor, NewSlot, Password, Platform, RekeyClock, SlotId, Start, Store,
};

use crate::dir_origin::DirOrigin;
use crate::entropy::OsEntropy;
use crate::erase_record::write_erase_record;
use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::record::unix_to_clock;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::with_desktop_env;
use crate::wallet_erase::{erase_entries, OwnedItems};
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// A locked, empty wallet directory that no store has committed to yet.
pub(crate) struct NewWallet {
    pub(crate) root: HardenedRoot,
    states: WalletStates,
    pub(crate) origin: DirOrigin,
}

impl NewWallet {
    /// Locks an empty directory, lets `start` sweep an interrupted create's leftovers and excludes
    /// the directory from Time Machine before any secret reaches the disk.
    pub(crate) fn lock(
        dir: &Path,
        kc: &mut dyn KeychainBackend,
        now_unix: u64,
    ) -> Result<Self, StorageError> {
        let (mut root, mut origin) = HardenedRoot::create_empty(dir.to_path_buf())?;
        let (secs, day) = unix_to_clock(now_unix);
        let (path, fd, dev_ino) = (root.path().to_path_buf(), root.dir_fd(), root.dev_ino());
        let mut states = WalletStates::new(path, fd, dev_ino, RekeyClock::at_rekey(secs, day));
        let started = with_desktop_env(&mut root, &mut states, kc, |env| {
            start(env, Platform::Desktop)
        });
        match started {
            Ok(Start::Empty) => {}
            Ok(Start::Keyring(_)) => return Err(StorageError::AlreadyExists),
            Err(err) => {
                let _ = origin.restore(root);
                return Err(StorageError::KeyslotStart(err));
            }
        }
        root.apply_time_machine_exclusion();
        origin.note_exclusion(root.backup_warning().is_none());
        Ok(Self {
            root,
            states,
            origin,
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
    /// the directory.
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
        if rolled_back(err) {
            let _ = self.origin.restore(self.root);
        }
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

/// `Store::create` refused before any write, or rolled back under a passing owner guard. Nothing
/// of the new store remains, so the directory can go back to its prior mode and exclusion.
fn rolled_back(err: &ChangeError) -> bool {
    matches!(
        err,
        ChangeError::InvalidSlot(_)
            | ChangeError::NotCommitted(_)
            | ChangeError::BelowFloor
            | ChangeError::FloorUnreadable(_)
    )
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
) {
    let store_id = wallet.store_id();
    let mut root = wallet.into_root();
    let owned = OwnedItems {
        store_id,
        live_slots: vec![kc_slot],
        with_floor: true,
    };
    let erased =
        write_erase_record(&root).and_then(|()| erase_entries(&mut root, Some(&owned), kc));
    if erased.is_ok() {
        let _ = origin.restore(root);
    }
}
