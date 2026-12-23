//! This module builds post-unlock cleanup plans and removes obsolete leftovers (design 24).

mod plan;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_crash;
#[cfg(test)]
mod tests_crash_helpers;
#[cfg(test)]
mod tests_debug;
#[cfg(test)]
mod tests_desktop_crash;
#[cfg(test)]
mod tests_desktop_faults;
#[cfg(test)]
mod tests_desktop_helpers;
#[cfg(test)]
mod tests_faults;
#[cfg(test)]
mod tests_floor_raise;
#[cfg(test)]
mod tests_open_crash;

use core::fmt;

pub(crate) use plan::CleanupPlan;

use crate::format::{Keyring, Platform};
use crate::keystore_calls::delete_alias_if_present;
use crate::pending::{settle, Proof};
use crate::platform::{Env, FloorError, IoError, KeyError};
use crate::store::{FloorCheckError, Store};

/// This enum names why post-unlock cleanup inside [`crate::Store::open`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupError {
    /// The store session locked after an earlier failure or a newer session and must be opened
    /// again.
    Locked,
    /// The keyring on disk differs from the keyring this session opened, so cleanup deleted
    /// nothing and the store session locked.
    KeyringChanged,
    /// The desktop version floor is above this session's generation, so cleanup deleted nothing
    /// and the store session locked.
    BelowFloor,
    /// Syncing `keyring` or the root directory failed, so nothing was deleted.
    Sync(IoError),
    /// Listing or erasing obsolete `state-*` directories failed.
    Io(IoError),
    /// Listing or deleting obsolete factor items or hardware keys failed.
    Keystore(KeyError),
    /// An obsolete `state-*` directory remained when checked after erasure.
    StateStillPresent,
    /// An obsolete factor item or hardware alias remained when checked after deletion.
    AliasStillPresent,
    /// Reading or raising the desktop version floor failed, and the store session locked.
    Floor(FloorError),
    /// The `enclave-pending` record is malformed, corrupt or belongs to another store or platform.
    PendingRecord,
}

impl fmt::Display for CleanupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CleanupError::Locked => f.write_str("the store session is locked"),
            CleanupError::KeyringChanged => {
                f.write_str("the keyring on disk differs from the keyring this session opened")
            }
            CleanupError::BelowFloor => {
                f.write_str("the keyring generation is below the recorded version floor")
            }
            CleanupError::Sync(err) => write!(f, "cleanup sync failed before any deletion, {err}"),
            CleanupError::Io(err) => err.fmt(f),
            CleanupError::Keystore(err) => err.fmt(f),
            CleanupError::StateStillPresent => {
                f.write_str("an obsolete state directory remained after cleanup")
            }
            CleanupError::AliasStillPresent => {
                f.write_str("an obsolete factor item or hardware alias remained after cleanup")
            }
            CleanupError::Floor(err) => err.fmt(f),
            CleanupError::PendingRecord => f.write_str("the pending Enclave key record is invalid"),
        }
    }
}

impl std::error::Error for CleanupError {}

impl Store {
    /// Syncs `keyring` and the root directory, deletes obsolete leftovers and raises the floor.
    ///
    /// On the desktop with a floor backend, cleanup reads the floor first and locks without
    /// deleting anything if the floor is unreadable or above this session's generation. If either
    /// sync fails, cleanup stops immediately without deleting any state or key. Cleanup checks the
    /// disk keyring and floor at entry and again after listing entries right before deleting, and
    /// locks this session while deleting nothing whenever disk or floor changed. Deletions follow
    /// design 24's listed order (state directories, root sync, binding keys, factor keys). On the
    /// desktop, raising the floor still runs even when a deletion fails, and a floor error locks
    /// this session.
    pub(crate) fn cleanup(&mut self, env: &mut Env<'_>) -> Result<(), CleanupError> {
        if self.is_locked() {
            return Err(CleanupError::Locked);
        }
        if !self.matches_session(env) {
            self.lock();
            return Err(CleanupError::Locked);
        }
        self.require_floor_for_cleanup(env)?;
        self.require_disk_for_cleanup(env)?;
        env.root.sync_keyring().map_err(CleanupError::Sync)?;
        env.root.sync_root().map_err(CleanupError::Sync)?;
        let delete_err = match run_cleanup_deletions(self, env, &mut Default::default()) {
            PlanStep::Abort(err) => {
                self.lock();
                return Err(err);
            }
            PlanStep::Done(err) => err,
        };
        self.raise_desktop_floor(env)?;
        match delete_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    fn require_disk_for_cleanup(&mut self, env: &mut Env<'_>) -> Result<(), CleanupError> {
        match self.matches_disk(env) {
            Ok(true) => Ok(()),
            Ok(false) => {
                self.lock();
                Err(CleanupError::KeyringChanged)
            }
            Err(err) => {
                self.lock();
                Err(CleanupError::Io(err))
            }
        }
    }

    fn require_floor_for_cleanup(&mut self, env: &mut Env<'_>) -> Result<(), CleanupError> {
        match self.check_desktop_floor(env) {
            Ok(()) => Ok(()),
            Err(FloorCheckError::Unreadable(err)) => {
                self.lock();
                Err(CleanupError::Floor(err))
            }
            Err(FloorCheckError::BelowFloor) => {
                self.lock();
                Err(CleanupError::BelowFloor)
            }
        }
    }

    fn raise_desktop_floor(&mut self, env: &mut Env<'_>) -> Result<(), CleanupError> {
        if self.platform().uses_floor() {
            if let Some(floor) = env.floor.as_deref_mut() {
                if let Err(err) = floor.raise(&self.store_id(), self.generation()) {
                    self.lock();
                    return Err(CleanupError::Floor(err));
                }
            }
        }
        Ok(())
    }
}

pub(crate) enum PlanStep {
    Done(Option<CleanupError>),
    Abort(CleanupError),
}

pub(crate) fn list_cleanup_plan(
    keyring: &Keyring,
    env: &mut Env<'_>,
) -> Result<CleanupPlan, CleanupError> {
    let states = env.root.states().map_err(CleanupError::Io)?;
    let aliases = if keyring.header().platform == Platform::Phone {
        env.keystore.aliases().map_err(CleanupError::Keystore)?
    } else {
        Vec::new()
    };
    Ok(CleanupPlan::from_listings(keyring, &states, &aliases))
}

pub(crate) fn run_cleanup_deletions(
    store: &Store,
    env: &mut Env<'_>,
    retired: &mut crate::hardware::Retired,
) -> PlanStep {
    // The authenticated old slot and pending record identify keys even if listing states fails.
    let plan = list_cleanup_plan(store.keyring(), env);
    if let Err(err) = &plan {
        if retired.is_empty() && store.platform() == Platform::Phone {
            return PlanStep::Done(Some(*err));
        }
    }
    if let Err(err) = recheck_floor_and_disk(store, env) {
        return PlanStep::Abort(err);
    }
    let mut issue = plan.map_or_else(Some, |plan| apply_and_verify_plan(env, &plan));
    if store.platform() != Platform::Phone {
        if let Err(err) = settle(env, Proof::Keyring(store.keyring())) {
            record_err(&mut issue, err);
        }
    }
    if let Err(err) = retired.delete_keychain(env.keystore) {
        record_err(&mut issue, err);
    }
    PlanStep::Done(issue)
}

pub(crate) fn recheck_floor_and_disk(store: &Store, env: &mut Env<'_>) -> Result<(), CleanupError> {
    match store.check_desktop_floor(env) {
        Ok(()) => {}
        Err(FloorCheckError::Unreadable(err)) => return Err(CleanupError::Floor(err)),
        Err(FloorCheckError::BelowFloor) => return Err(CleanupError::BelowFloor),
    }
    match store.matches_disk(env) {
        Ok(true) => Ok(()),
        Ok(false) => Err(CleanupError::KeyringChanged),
        Err(err) => Err(CleanupError::Io(err)),
    }
}

/// Applies `plan` in design 24's order (states, root sync, binding keys, factor keys) and verifies.
pub(crate) fn apply_and_verify_plan(env: &mut Env<'_>, plan: &CleanupPlan) -> Option<CleanupError> {
    let mut first_err = apply_plan(env, plan).err();
    if let Err(err) = verify_plan(env, plan) {
        if first_err.is_none() {
            first_err = Some(err);
        }
    }
    first_err
}

/// Erases the old state directories, then deletes the old binding keys and factor keys, in
/// design 24's order. The plan lists binding aliases before factor aliases.
fn apply_plan(env: &mut Env<'_>, plan: &CleanupPlan) -> Result<(), CleanupError> {
    let mut first_err: Option<CleanupError> = None;
    for dir in &plan.erase_states {
        if let Err(err) = env.root.erase_state(dir) {
            record_err(&mut first_err, CleanupError::Io(err));
        }
    }
    // An erased directory entry lasts through a power loss only once the root syncs.
    if !plan.erase_states.is_empty() {
        if let Err(err) = env.root.sync_root() {
            record_err(&mut first_err, CleanupError::Io(err));
        }
    }
    for alias in &plan.delete_aliases {
        if let Err(err) = delete_alias_if_present(env.keystore, alias) {
            record_err(&mut first_err, CleanupError::Keystore(err));
        }
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn verify_plan(env: &mut Env<'_>, plan: &CleanupPlan) -> Result<(), CleanupError> {
    if !plan.erase_states.is_empty() {
        let states = env.root.states().map_err(CleanupError::Io)?;
        if plan
            .erase_states
            .iter()
            .any(|old| states.iter().any(|cur| cur == old))
        {
            return Err(CleanupError::StateStillPresent);
        }
    }
    if !plan.delete_aliases.is_empty() {
        let aliases = env.keystore.aliases().map_err(CleanupError::Keystore)?;
        if plan
            .delete_aliases
            .iter()
            .any(|old| aliases.iter().any(|cur| cur == old))
        {
            return Err(CleanupError::AliasStillPresent);
        }
    }
    Ok(())
}

fn record_err(slot: &mut Option<CleanupError>, err: CleanupError) {
    if slot.is_none() {
        *slot = Some(err);
    }
}
