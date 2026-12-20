//! Session, disk, generation and desktop floor guards for store changes.

use super::{ChangeCause, ChangeError};
use crate::commit::Created;
use crate::format::Platform;
use crate::keys::{SlotId, StoreId};
use crate::platform::Env;
use crate::store::{FloorCheckError, Fresh, Store};

/// Staging error separating ordinary rollbacks from disk or floor aborts that delete nothing.
pub(super) enum StageError {
    Rollback(ChangeCause),
    Abort(ChangeError),
}

impl From<ChangeCause> for StageError {
    fn from(cause: ChangeCause) -> Self {
        Self::Rollback(cause)
    }
}

pub(super) fn fail_rolling_back<T>(
    env: &mut Env<'_>,
    owner: Option<&Store>,
    created: &mut Created,
    res: Result<T, StageError>,
) -> Result<T, ChangeError> {
    match res {
        Ok(val) => Ok(val),
        Err(StageError::Abort(err)) => Err(err),
        Err(StageError::Rollback(cause)) => {
            created.rollback(env, owner, Some(cause))?;
            Err(ChangeError::NotCommitted(cause))
        }
    }
}

/// Ensures no keyring exists on disk before `Store::create` writes `state-0000000000000001`.
pub(super) fn require_empty_root(env: &mut Env<'_>) -> Result<(), ChangeError> {
    match env.root.read_keyring() {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(ChangeError::StoreExists),
        Err(err) => Err(ChangeError::KeyringUnreadable(err)),
    }
}

/// Reads the desktop version floor for a new store identifier, requiring `Ok(None)` to proceed.
pub(super) fn check_create_floor(
    env: &mut Env<'_>,
    platform: Platform,
    store_id: StoreId,
) -> Result<(), ChangeError> {
    if platform != Platform::Desktop {
        return Ok(());
    }
    let Some(floor) = env.floor.as_deref_mut() else {
        return Ok(());
    };
    match floor
        .read(&store_id)
        .map_err(ChangeError::FloorUnreadable)?
    {
        None => Ok(()),
        Some(_) => Err(ChangeError::BelowFloor),
    }
}

impl Store {
    pub(super) fn require_live_session(&mut self, env: &Env<'_>) -> Result<(), ChangeError> {
        if self.is_locked() {
            return Err(ChangeError::Locked);
        }
        if !self.matches_session(env) {
            self.lock();
            return Err(ChangeError::StaleStore);
        }
        Ok(())
    }

    pub(super) fn require_fresh(&self, fresh: &Fresh) -> Result<(), ChangeError> {
        if !fresh.matches(self) {
            return Err(ChangeError::StaleFresh);
        }
        Ok(())
    }

    pub(super) fn require_floor_current(&mut self, env: &mut Env<'_>) -> Result<(), ChangeError> {
        match self.check_desktop_floor(env) {
            Ok(()) => Ok(()),
            Err(FloorCheckError::Unreadable(err)) => {
                self.lock();
                Err(ChangeError::FloorUnreadable(err))
            }
            Err(FloorCheckError::BelowFloor) => {
                self.lock();
                Err(ChangeError::BelowFloor)
            }
        }
    }

    pub(super) fn require_on_disk(&mut self, env: &mut Env<'_>) -> Result<(), ChangeError> {
        self.require_floor_current(env)?;
        match self.matches_disk(env) {
            Ok(true) => Ok(()),
            Ok(false) => {
                self.lock();
                Err(ChangeError::StaleStore)
            }
            Err(err) => {
                self.lock();
                Err(ChangeError::KeyringUnreadable(err))
            }
        }
    }

    pub(super) fn require_slot_exists(&self, slot: SlotId) -> Result<(), ChangeError> {
        if !self.keyring().slots().iter().any(|s| s.id == slot) {
            return Err(ChangeError::SlotNotFound);
        }
        Ok(())
    }

    pub(super) fn next_generation(&self) -> Result<u64, ChangeError> {
        self.generation()
            .checked_add(1)
            .ok_or(ChangeError::GenerationMax)
    }
}
