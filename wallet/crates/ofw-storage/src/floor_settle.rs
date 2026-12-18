//! The last floor check after an open or a change. Another copy of the store can change the floor
//! item while this copy opens or commits, after the checks inside `ofw-keyslot` ran.

#![forbid(unsafe_code)]

use ofw_keyslot::{CleanupIssue, FloorError, MissingFloor, OpenError, StoreId, VersionFloor};

use crate::floor::KeychainFloor;
use crate::keychain::KeychainBackend;
use crate::unlock::map_open_err;
use crate::StorageError;

/// Says why the last floor check refused a store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unsettled {
    /// Another copy raised the floor above this store's generation, so this copy is stale.
    Above,
    /// The floor item is gone or malformed, and the user didn't confirm an open without the item.
    Missing,
    /// The keychain failed, or the floor stayed below the generation after the raise.
    Floor(FloorError),
}

impl Unsettled {
    /// Maps the refusal of an open to the error that the open returns.
    pub(crate) fn open_error(self) -> StorageError {
        match self {
            Self::Above => StorageError::BelowFloor,
            Self::Missing => StorageError::MissingFloor,
            Self::Floor(err) => map_open_err(OpenError::FloorUnreadable(err)),
        }
    }

    /// Maps the refusal of a committed change to the cleanup issue that the change reports. A
    /// change accepts a missing floor, so `Missing` never reaches this mapping.
    pub(crate) fn cleanup_issue(self) -> CleanupIssue {
        match self {
            Self::Above => CleanupIssue::BelowFloor,
            Self::Missing => CleanupIssue::Floor(FloorError::Io),
            Self::Floor(err) => CleanupIssue::Floor(err),
        }
    }
}

/// Reads the floor of `store` once more after an open or a change at `generation`. A floor above
/// the generation refuses the store. A missing floor needs `MissingFloor::Accept`. A lower floor,
/// or a missing floor that the user accepted, gets the bounded raise again, and a last read decides.
pub(crate) fn settle_floor(
    kc: &mut dyn KeychainBackend,
    store: &StoreId,
    generation: u64,
    missing: MissingFloor,
) -> Result<(), Unsettled> {
    if !kc.supports_floor() {
        return Ok(());
    }
    let mut floor = KeychainFloor::new(kc);
    let seen = floor.read(store).map_err(Unsettled::Floor)?;
    if seen.is_none() && missing == MissingFloor::Refuse {
        return Err(Unsettled::Missing);
    }
    if !needs_raise(seen, generation)? {
        return Ok(());
    }
    floor.raise(store, generation).map_err(Unsettled::Floor)?;
    match needs_raise(floor.read(store).map_err(Unsettled::Floor)?, generation)? {
        false => Ok(()),
        true => Err(Unsettled::Floor(FloorError::Io)),
    }
}

/// Reports whether the floor `seen` is missing or below `generation`. A floor above refuses.
fn needs_raise(seen: Option<u64>, generation: u64) -> Result<bool, Unsettled> {
    match seen {
        Some(seen) if seen > generation => Err(Unsettled::Above),
        Some(seen) => Ok(seen < generation),
        None => Ok(true),
    }
}
