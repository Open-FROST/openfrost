//! The proof that this folder's keyring owns the unlock items that erase deletes.
//!
//! A live `pwslot` item must open the keyring at or above the floor. Without that proof, erase
//! deletes only the folder's own staging item. The live items go last, so an interrupted erase
//! keeps the proof for its retry.

#![forbid(unsafe_code)]

use ofw_keyslot::StoreId;
use ofw_keyslot::{CleanupError, Keyring, MissingFloor, OpenError, RekeyClock, SlotId};

use crate::keychain::KeychainBackend;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock_ops::try_live_pwslots;
use crate::StorageError;

/// The store whose unlock items erase may delete, and the slots that its keyring still holds.
pub(crate) struct OwnedItems {
    pub(crate) store_id: StoreId,
    pub(crate) live_slots: Vec<SlotId>,
    /// Deletes the store's floor item too. Only a rollback sets this, because its store never
    /// reached a caller, so no older copy of the store needs the floor.
    pub(crate) with_floor: bool,
}

impl OwnedItems {
    /// Describes the items of a new store that a rollback deletes. The session that made the
    /// store proves ownership.
    pub(crate) fn of_new_store(store_id: StoreId, kc_slot: SlotId) -> Self {
        Self {
            store_id,
            live_slots: vec![kc_slot],
            with_floor: true,
        }
    }
}

/// Returns the store's items when a live `pwslot` item opens `keyring` at or above the floor.
///
/// A missing floor counts as confirmed, because erase deletes the store. A keychain error, a
/// failed floor read or a failed sync stops erase with its record kept, because the failure can
/// pass.
pub(crate) fn prove_ownership(
    root: &mut HardenedRoot,
    keyring: &Keyring,
    kc: &mut dyn KeychainBackend,
) -> Result<Option<OwnedItems>, StorageError> {
    if !kc.supports_floor() {
        return Ok(None);
    }
    let mut states = erase_states(root);
    let live_slots = live_items(root, &mut states, keyring, kc)?;
    Ok(live_slots.map(|live_slots| OwnedItems {
        store_id: keyring.header().store_id,
        live_slots,
        with_floor: false,
    }))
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
