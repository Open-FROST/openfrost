//! Store changes (create, add, remove, replace and re-key) and enrollment round trips.

mod build;
mod enroll;
mod error;
mod guards;
mod stage;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_binding;
#[cfg(test)]
mod tests_canary;
#[cfg(test)]
mod tests_cleanup_issue;
#[cfg(test)]
mod tests_desktop;
#[cfg(test)]
mod tests_empty_rollback;
#[cfg(test)]
mod tests_entropy;
#[cfg(test)]
mod tests_entropy_desktop;
#[cfg(test)]
mod tests_errors;
#[cfg(test)]
mod tests_factor_fault;
#[cfg(test)]
mod tests_locked;
#[cfg(test)]
mod tests_races;
#[cfg(test)]
mod tests_races_swap;
#[cfg(test)]
mod tests_rollback;
#[cfg(test)]
mod tests_rollback_floor;
#[cfg(test)]
mod tests_session;
#[cfg(test)]
mod tests_session_root;
#[cfg(test)]
mod tests_stale;
#[cfg(test)]
mod tests_step7;
#[cfg(test)]
mod tests_unreadable;
mod types;

pub use error::{ChangeCause, ChangeError, CleanupIssue, KeychainPendingCause, SlotConfigError};
pub use types::{NewFactor, NewSlot, Rekey};

use enroll::validate_new_slot;
use guards::{check_create_floor, fail_rolling_back, require_empty_root, StageError};
use stage::{stage_add, stage_create, stage_rekey};

use crate::commit::{commit_bytes, finish_floor_only_step_seven, finish_rekey_step_seven, Created};
use crate::entropy::Entropy;
use crate::format::{Platform, MAX_SLOTS};
use crate::keys::SlotId;
use crate::platform::Env;
use crate::store::{Fresh, Store};

/// Initial generation and state_gen of a newly created store.
pub(super) const INITIAL_GENERATION: u64 = 1;

impl Store {
    /// Creates a new store, writes `state-0000000000000001`, enrolls `first` and commits.
    ///
    /// Callers must pass this build's own [`Platform`] in `platform`. After the commit succeeds,
    /// this method records a new session number with [`crate::Root::set_session`], making the
    /// returned handle the only live session on `env.root`.
    ///
    /// [`ChangeError::Damaged`] and [`ChangeError::Cleanup`] come after the commit, so the new
    /// store exists on disk although no handle returns. After [`ChangeError::Uncertain`] it may
    /// exist. [`ChangeError::KeychainPending`] names a new item left after a guard refusal
    /// or an uncertain commit. The caller then runs [`crate::start`], opens the store with [`Store::open`] when a
    /// keyring exists, and creates again only on an empty root, because a second `create` refuses
    /// with [`ChangeError::StoreExists`].
    pub fn create(
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        platform: Platform,
        first: &NewSlot<'_>,
    ) -> Result<Store, ChangeError> {
        validate_new_slot(platform, first).map_err(ChangeError::InvalidSlot)?;
        require_empty_root(env)?;
        let (_, parsed, slot_set, mk, state_key) = Created::run(env, None, |env, _, created| {
            let staged = stage_create(env, rng, platform, first, created);
            let candidate = fail_rolling_back(env, None, created, staged)?;
            if let Err(err) = check_create_floor(env, platform, candidate.1.header().store_id) {
                created.rollback(env, None, Some(err.creation_cause()))?;
                return Err(err.into());
            }
            commit_bytes(env, &candidate.0, None, created)?;
            Ok(candidate)
        })?;
        let session = Store::begin_session(env);
        env.states
            .adopt(INITIAL_GENERATION, &state_key)
            .map_err(ChangeError::Damaged)?;
        drop(state_key);
        finish_floor_only_step_seven(env, platform, parsed.header().store_id, INITIAL_GENERATION)?;
        let mut store = Store::from_opened(parsed, slot_set, mk);
        store.set_session(session);
        Ok(store)
    }

    /// Enrolls and commits a new slot without changing the master key, binding key or state.
    pub fn add(
        &mut self,
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        fresh: Fresh,
        slot: &NewSlot<'_>,
    ) -> Result<SlotId, ChangeError> {
        self.require_live_session(env)?;
        self.require_fresh(&fresh)?;
        if self.keyring().slots().len() >= MAX_SLOTS {
            return Err(ChangeError::TooManySlots);
        }
        let next_gen = self.next_generation()?;
        validate_new_slot(self.platform(), slot).map_err(ChangeError::InvalidSlot)?;
        self.require_on_disk(env)?;
        let (_, parsed, slot_set, new_id) = self.stage_and_commit(
            env,
            |store, env, created| stage_add(store, env, rng, next_gen, slot, created),
            |candidate| &candidate.0,
        )?;
        self.replace_state(parsed, slot_set, None);
        if let Err(err) =
            finish_floor_only_step_seven(env, self.platform(), self.store_id(), self.generation())
        {
            self.lock();
            return Err(err);
        }
        Ok(new_id)
    }

    /// Removes `slot` and re-keys the store, refusing the last slot or removing the last checked slot.
    ///
    /// Callers must populate `passed_check` only with slots whose hardware keys passed the app's
    /// start-up check, because this crate has no way to verify the start-up check.
    /// Removing a native factor requires a keychain adapter. Retain the old public names for
    /// recovery. Deletion takes away that factor from every copy sharing the item.
    pub fn remove(
        &mut self,
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        fresh: Fresh,
        slot: SlotId,
        passed_check: &[SlotId],
    ) -> Result<(), ChangeError> {
        self.require_live_session(env)?;
        self.require_fresh(&fresh)?;
        self.require_slot_exists(slot)?;
        if self.keyring().slots().len() <= 1 {
            return Err(ChangeError::LastSlot);
        }
        let has_checked = self
            .keyring()
            .slots()
            .iter()
            .any(|s| s.id != slot && passed_check.contains(&s.id));
        if !has_checked {
            return Err(ChangeError::NoCheckedSlotRemaining);
        }
        let next_gen = self.next_generation()?;
        self.run_rekey_commit(env, rng, next_gen, Some(slot), None)
            .map(|_| ())
    }

    /// Replaces `old` with `new` in one atomic re-key commit with enrollment's round trip.
    /// A native factor in `old` has the same adapter and recovery requirements as [`Store::remove`].
    pub fn replace(
        &mut self,
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        fresh: Fresh,
        old: SlotId,
        new: &NewSlot<'_>,
    ) -> Result<SlotId, ChangeError> {
        self.require_live_session(env)?;
        self.require_fresh(&fresh)?;
        self.require_slot_exists(old)?;
        validate_new_slot(self.platform(), new).map_err(ChangeError::InvalidSlot)?;
        let next_gen = self.next_generation()?;
        self.run_rekey_commit(env, rng, next_gen, Some(old), Some(new))
            .map(|id| id.expect("replace enrolls one new slot"))
    }

    /// Re-keys the store without changing its slots, drawing a new master key and phone binding key.
    pub fn rekey(
        &mut self,
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        reason: Rekey,
    ) -> Result<(), ChangeError> {
        self.require_live_session(env)?;
        match reason {
            Rekey::Monthly | Rekey::BackupConfirmed => {}
            Rekey::Requested(fresh) | Rekey::DateRecovery(fresh) => self.require_fresh(&fresh)?,
        }
        let next_gen = self.next_generation()?;
        self.run_rekey_commit(env, rng, next_gen, None, None)
            .map(|_| ())
    }

    fn stage_and_commit<T>(
        &mut self,
        env: &mut Env<'_>,
        stage: impl FnOnce(&Store, &mut Env<'_>, &mut Created) -> Result<T, StageError>,
        bytes: impl FnOnce(&T) -> &[u8],
    ) -> Result<T, ChangeError> {
        Created::run(env, Some(self), |env, owner, created| {
            let store = owner.expect("an existing store owns this change");
            let staged = stage(store, env, created);
            let result =
                fail_rolling_back(env, Some(store), created, staged).and_then(|candidate| {
                    store.require_floor_current(env)?;
                    commit_bytes(env, bytes(&candidate), Some(store), created)?;
                    Ok(candidate)
                });
            if matches!(
                result,
                Err(ChangeError::Uncertain(_)
                    | ChangeError::StaleStore
                    | ChangeError::BelowFloor
                    | ChangeError::FloorUnreadable(_)
                    | ChangeError::KeyringUnreadable(_))
            ) {
                store.lock();
            }
            result
        })
    }

    fn retired_item(
        &self,
        env: &mut Env<'_>,
        exclude: Option<SlotId>,
    ) -> Result<Option<crate::keychain::ItemId>, ChangeError> {
        let retired = exclude.and_then(|id| crate::keychain::removed_item(self.keyring(), id));
        if retired.is_some() && env.keystore.keychain().is_none() {
            let cause = ChangeCause::Keystore(crate::KeyError::Unavailable);
            return Err(ChangeError::NotCommitted(cause));
        }
        Ok(retired)
    }

    fn run_rekey_commit(
        &mut self,
        env: &mut Env<'_>,
        rng: &mut dyn Entropy,
        next_gen: u64,
        exclude: Option<SlotId>,
        enroll_new: Option<&NewSlot<'_>>,
    ) -> Result<Option<SlotId>, ChangeError> {
        self.require_on_disk(env)?;
        let mut retired = self.retired_item(env, exclude)?;
        let (_, parsed, slot_set, new_mk, state_key, new_id) = self.stage_and_commit(
            env,
            |store, env, created| {
                stage_rekey(store, env, rng, next_gen, exclude, enroll_new, created)
            },
            |candidate| &candidate.0,
        )?;
        if let Err(err) = env.states.adopt(next_gen, &state_key) {
            self.lock();
            return Err(ChangeError::Damaged(err).with_pending_item(retired));
        }
        drop(state_key);
        self.replace_state(parsed, slot_set, Some(new_mk));
        finish_rekey_step_seven(self, env, &mut retired)
            .map_err(|err| err.with_pending_item(retired))?;
        // Step 7 swept and verified every leftover the open's cleanup may have left behind.
        self.set_cleanup_issue(None);
        Ok(new_id)
    }
}
