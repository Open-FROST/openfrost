//! These proofs show that this folder's keyring owns the unlock items that erase deletes.
//!
//! Erase accepts three proofs, in this order. A live `pwslot` item opens the keyring, the
//! registry lists this folder for the keyring's store, or a staging item opens the keyring. Each
//! proof outlives the weaker ones during the deletions, so an interrupted erase keeps a proof for
//! its retry.

#![forbid(unsafe_code)]

use ofw_keyslot::StoreId;
use ofw_keyslot::{CleanupError, Keyring, MissingFloor, OpenError, RekeyClock, SlotId};

use crate::dir_registry::{is_registered, lists_another, Folder};
use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock_ops::{load_kc_pwd, open_matching_password_slot, try_live_pwslots};
use crate::StorageError;

/// The store whose unlock items erase may delete, and the slots that its keyring still holds.
pub(crate) struct OwnedItems {
    pub(crate) store_id: StoreId,
    pub(crate) live_slots: Vec<SlotId>,
    /// Lists the staging items of other folders whose secret opens this keyring.
    pub(crate) staged: Vec<String>,
    /// Holds `true` when the registry lists another folder for the store. Erase then keeps the
    /// store's unlock items for that folder.
    pub(crate) shared: bool,
    /// Deletes the store's floor item too. Only a rollback sets this, because its store never
    /// reached a caller, so no older copy of the store needs the floor.
    pub(crate) with_floor: bool,
}

impl OwnedItems {
    /// Describes the items that erase found a proof for. A shared store keeps every item, and
    /// erase deletes this folder's own staging item in a separate step.
    fn proven(
        store_id: StoreId,
        live_slots: Vec<SlotId>,
        mut staged: Vec<String>,
        shared: bool,
        folder: &Folder,
    ) -> Self {
        let own = folder.staging_account();
        staged.retain(|account| !shared && *account != own);
        Self {
            store_id,
            live_slots,
            staged,
            shared,
            with_floor: false,
        }
    }

    /// Describes the items of a new store that a rollback deletes. The session that made the
    /// store proves ownership, and the rollback still keeps the items for another folder.
    pub(crate) fn of_new_store(
        store_id: StoreId,
        kc_slot: SlotId,
        folder: &Folder,
        kc: &dyn KeychainBackend,
    ) -> Result<Self, StorageError> {
        Ok(Self {
            store_id,
            live_slots: vec![kc_slot],
            staged: Vec::new(),
            shared: lists_another(kc, store_id, folder)?,
            with_floor: true,
        })
    }
}

/// Returns the store's items when one of the three proofs holds for `keyring`.
///
/// A missing floor counts as confirmed, because erase deletes the store. A keychain error, a
/// failed floor read or a failed sync stops erase with its record kept, because the failure can
/// pass. Erase looks for opening staging items only when no stronger proof holds, or when this
/// folder is the store's last folder.
pub(crate) fn prove_ownership(
    root: &mut HardenedRoot,
    keyring: &Keyring,
    folder: &Folder,
    kc: &mut dyn KeychainBackend,
) -> Result<Option<OwnedItems>, StorageError> {
    if !kc.supports_floor() {
        return Ok(None);
    }
    let mut states = erase_states(root);
    let store_id = keyring.header().store_id;
    let proven = match live_items(root, &mut states, keyring, kc)? {
        Some(slots) => Some(slots),
        None => is_registered(kc, store_id, folder)?.then(Vec::new),
    };
    let shared = proven.is_some() && lists_another(kc, store_id, folder)?;
    let staged = match shared {
        true => Vec::new(),
        false => opening_staging_items(root, &mut states, keyring, kc)?,
    };
    let (live_slots, shared) = match proven {
        Some(slots) => (slots, shared),
        None if staged.is_empty() => return Ok(None),
        None => (Vec::new(), lists_another(kc, store_id, folder)?),
    };
    let items = OwnedItems::proven(store_id, live_slots, staged, shared, folder);
    Ok(Some(items))
}

/// Makes the state handle that erase's opens use. Erase never writes a state, so the re-key clock
/// stays at zero.
fn erase_states(root: &HardenedRoot) -> WalletStates {
    let (path, fd, dev_ino) = (root.path().to_path_buf(), root.dir_fd(), root.dev_ino());
    WalletStates::new(path, fd, dev_ino, RekeyClock::at_rekey(0, 0))
}

/// Returns the keyring's slots when a live `pwslot` item opens the keyring at or above the floor.
fn live_items(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    kc: &mut dyn KeychainBackend,
) -> Result<Option<Vec<SlotId>>, StorageError> {
    let mut saw_mismatch = false;
    let missing = MissingFloor::Accept;
    match try_live_pwslots(root, states, keyring, kc, missing, &mut saw_mismatch) {
        Ok(store) => Ok(store.map(|store| store.slot_ids())),
        Err(err) if disproves_ownership(&err) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Returns every staging item, of any folder, whose secret opens the keyring at or above the
/// floor. Each candidate costs one slot open, so erase calls this only when the result matters.
fn opening_staging_items(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    kc: &mut dyn KeychainBackend,
) -> Result<Vec<String>, StorageError> {
    let mut accounts = kc.list_accounts(KeychainDomain::UnlockSecret)?;
    accounts.retain(|account| account.starts_with("staging."));
    let mut opening = Vec::new();
    for account in accounts {
        let Some((_, pwd)) = load_kc_pwd(kc, &account)? else {
            continue;
        };
        match open_matching_password_slot(root, states, keyring, &pwd, kc, MissingFloor::Accept) {
            Ok(_) => opening.push(account),
            Err(StorageError::WrongCredentials) => {}
            Err(err) if disproves_ownership(&err) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(opening)
}

/// Reports whether an open failure shows that the item can't prove ownership. A keyring below the
/// floor is an older copy, and the newer keyring owns the items. A keyring that fails its own
/// checks proves nothing.
fn disproves_ownership(err: &StorageError) -> bool {
    matches!(
        err,
        StorageError::BelowFloor
            | StorageError::UnsupportedFactor
            | StorageError::Password(_)
            | StorageError::KeyslotOpen(
                OpenError::SlotSet(_)
                    | OpenError::SlotNotFound
                    | OpenError::MissingPassword
                    | OpenError::Cleanup(CleanupError::BelowFloor)
            )
    )
}
