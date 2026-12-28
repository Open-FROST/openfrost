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
    /// Boxed, because a rollback error carries a whole keychain item id.
    Abort(Box<ChangeError>),
}

impl From<ChangeError> for StageError {
    fn from(err: ChangeError) -> Self {
        Self::Abort(Box::new(err))
    }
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
        Err(StageError::Abort(err)) => Err(*err),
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

impl From<FloorCheckError> for ChangeError {
    fn from(err: FloorCheckError) -> Self {
        match err {
            FloorCheckError::BelowFloor => Self::BelowFloor,
            FloorCheckError::Unreadable(err) => Self::FloorUnreadable(err),
        }
    }
}

impl FloorCheckError {
    pub(super) fn creation_cause(&self) -> ChangeCause {
        match self {
            Self::BelowFloor => ChangeCause::FloorExists,
            Self::Unreadable(err) => ChangeCause::FloorUnreadable(*err),
        }
    }
}

/// Reads the desktop version floor for a new store identifier, requiring `Ok(None)` to proceed.
pub(super) fn check_create_floor(
    env: &mut Env<'_>,
    platform: Platform,
    store_id: StoreId,
) -> Result<(), FloorCheckError> {
    let backend = env.floor_for(platform);
    let Some(floor) = backend.map_err(FloorCheckError::Unreadable)? else {
        return Ok(());
    };
    match floor.read(&store_id).map_err(FloorCheckError::Unreadable)? {
        None => Ok(()),
        Some(_) => Err(FloorCheckError::BelowFloor),
    }
}

impl Store {
    pub(crate) fn require_live_session(&mut self, env: &Env<'_>) -> Result<(), ChangeError> {
        if self.is_locked() {
            return Err(ChangeError::Locked);
        }
        if !self.matches_session(env) {
            self.lock();
            return Err(ChangeError::StaleStore);
        }
        Ok(())
    }

    pub(crate) fn require_fresh(&self, fresh: &Fresh) -> Result<(), ChangeError> {
        if !fresh.matches(self) {
            return Err(ChangeError::StaleFresh);
        }
        Ok(())
    }

    pub(super) fn require_floor_current(&mut self, env: &mut Env<'_>) -> Result<(), ChangeError> {
        self.check_desktop_floor(env).map_err(|err| {
            self.lock();
            err.into()
        })
    }

    pub(crate) fn require_on_disk(&mut self, env: &mut Env<'_>) -> Result<(), ChangeError> {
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
