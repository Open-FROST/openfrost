//! Atomic keyring commit, pre-rename rollback and post-commit deletion checks.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::change::{ChangeCause, ChangeError, CleanupIssue};
use crate::cleanup::{run_cleanup_deletions, CleanupError, PlanStep};
use crate::format::Platform;
use crate::keys::StoreId;
use crate::platform::Env;
use crate::store::Store;

#[derive(Default)]
enum Recovery {
    #[default]
    All,
    NativeOnly,
    Disarmed,
}

/// Artifacts created during an in-progress change, subject to guarded rollback.
#[derive(Default)]
pub(crate) struct Created {
    pub(crate) new_keychain: Option<crate::keychain::ItemId>,
    pub(crate) new_factor_aliases: Vec<String>,
    pub(crate) new_binding_alias: Option<String>,
    pub(crate) new_state_dir: Option<String>,
    pub(crate) wrote_temp: bool,
    recovery: Recovery,
}

impl Created {
    /// Keep the artifact record outside the unwinding operation. Recovery always
    /// rechecks ownership, invalidates the interrupted session and resumes the panic.
    pub(crate) fn run<T>(
        env: &mut Env<'_>,
        mut owner: Option<&mut Store>,
        operation: impl FnOnce(&mut Env<'_>, Option<&mut Store>, &mut Self) -> Result<T, ChangeError>,
    ) -> Result<T, ChangeError> {
        let mut created = Self::default();
        let result = catch_unwind(AssertUnwindSafe(|| {
            operation(env, owner.as_deref_mut(), &mut created)
        }));
        match result {
            Ok(result) => result.map_err(|err| err.with_pending_item(created.new_keychain)),
            Err(payload) => {
                created.recover(env, owner.as_deref());
                if let Some(store) = owner {
                    store.lock();
                }
                resume_unwind(payload)
            }
        }
    }

    fn recover(&mut self, env: &mut Env<'_>, owner: Option<&Store>) {
        if matches!(self.recovery, Recovery::All) {
            let rollback = catch_unwind(AssertUnwindSafe(|| self.rollback(env, owner, None)));
            // A returned error includes guard refusals. Only a panic permits another attempt.
            if rollback.is_ok() {
                return;
            }
        }
        if matches!(self.recovery, Recovery::NativeOnly) && self.new_keychain.is_some() {
            // Cleanup may have run arbitrary platform code since the last ownership check.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                verify_owner(env, owner)?;
                self.delete_native(env, None)
            }));
        }
    }

    /// Deletes created artifacts only when [`verify_owner`] passes for `owner`.
    ///
    /// `owner` is the open store a change runs on, or `None` for `create`. The guard runs even
    /// when the change made nothing, so a keyring swap or a floor rise during the change still
    /// refuses and locks the session. When the guard fails, this method deletes nothing and
    /// returns its error.
    pub(crate) fn rollback(
        &mut self,
        env: &mut Env<'_>,
        owner: Option<&Store>,
        cause: Option<ChangeCause>,
    ) -> Result<(), ChangeError> {
        // A panic must never replay file or alias cleanup. The confirmed deposit
        // remains pending until the adapter verifies its deletion.
        self.recovery = Recovery::NativeOnly;
        verify_owner(env, owner)?;
        self.delete_files_and_aliases(env);
        self.delete_native(env, cause)
    }

    fn delete_native(
        &mut self,
        env: &mut Env<'_>,
        cause: Option<ChangeCause>,
    ) -> Result<(), ChangeError> {
        if let Some((store, slot, salt)) = self.new_keychain {
            crate::keychain_names(store, slot, salt)
                .delete_verified(env.keystore)
                .map_err(|issue| ChangeError::KeychainRollback {
                    store,
                    slot,
                    salt,
                    issue,
                    cause,
                })?;
            self.new_keychain = None;
        }
        Ok(())
    }

    fn delete_files_and_aliases(&mut self, env: &mut Env<'_>) {
        let mut touched_root = false;
        if self.wrote_temp {
            let _ = env.root.delete_temp();
            self.wrote_temp = false;
            touched_root = true;
        }
        if let Some(dir) = self.new_state_dir.take() {
            let _ = env.root.erase_state(&dir);
            touched_root = true;
        }
        if touched_root {
            let _ = env.root.sync_root();
        }
        if let Some(alias) = self.new_binding_alias.take() {
            let _ = env.keystore.delete(&alias);
        }
        for alias in self.new_factor_aliases.drain(..) {
            let _ = env.keystore.delete(&alias);
        }
    }
}

/// Checks that the keyring on disk is byte for byte `previous_keyring`, deleting nothing on error.
///
/// Every caller runs before the rename, or in the rollback after a failed rename whose read-back
/// showed the old keyring, so nothing committed and a read error is
/// [`ChangeError::KeyringUnreadable`].
fn verify_disk_keyring(
    env: &mut Env<'_>,
    previous_keyring: Option<&[u8]>,
) -> Result<(), ChangeError> {
    let on_disk = env
        .root
        .read_keyring()
        .map_err(ChangeError::KeyringUnreadable)?;
    if on_disk.as_deref() != previous_keyring {
        return Err(if previous_keyring.is_some() {
            ChangeError::StaleStore
        } else {
            ChangeError::StoreExists
        });
    }
    Ok(())
}

/// Checks that the crate may delete what a change made: for an open desktop `owner`, the floor is
/// readable and not above its generation, and the keyring on disk is byte for byte `owner`'s
/// keyring (still absent when `owner` is `None`, for `create`).
///
/// A floor above the generation means a newer keyring of this store exists and may own
/// `state-<g+1>`, so every deletion by name before the rename runs this check first. `create`
/// reads no floor here. Its `store_id` is new, so no keyring of that store can own what `create`
/// made, and `check_create_floor` already refused a floor record for that id.
pub(crate) fn verify_owner(env: &mut Env<'_>, owner: Option<&Store>) -> Result<(), ChangeError> {
    let Some(store) = owner else {
        return verify_disk_keyring(env, None);
    };
    store.check_desktop_floor(env)?;
    verify_disk_keyring(env, Some(&store.keyring().to_bytes()))
}

/// Executes design 24 "Files" step 5 (`write_temp`, `replace_keyring`, `sync_root`).
///
/// This function re-reads the keyring immediately before `write_temp` and deletes nothing if disk
/// no longer holds `owner`'s keyring or cannot be read. When `replace_keyring` returns an error,
/// this function reads the keyring back. Unchanged bytes roll back under [`verify_owner`] as
/// `NotCommitted`, or return the guard's error and delete nothing when the guard refuses, such as
/// `KeyringUnreadable` when its own read fails. Any other outcome, a failed read-back included,
/// returns `Uncertain` and deletes nothing.
pub(crate) fn commit_bytes(
    env: &mut Env<'_>,
    bytes: &[u8],
    owner: Option<&Store>,
    created: &mut Created,
) -> Result<(), ChangeError> {
    let previous = owner.map(|store| store.keyring().to_bytes());
    verify_disk_keyring(env, previous.as_deref())?;
    created.wrote_temp = true;
    if let Err(err) = env.root.write_temp(bytes) {
        created.rollback(env, owner, Some(ChangeCause::Io(err)))?;
        return Err(ChangeError::NotCommitted(ChangeCause::Io(err)));
    }
    // Even a panic inside rename can leave the new keyring live.
    created.recovery = Recovery::Disarmed;
    if let Err(err) = env.root.replace_keyring() {
        if keyring_unchanged(env, previous.as_deref()) {
            created.rollback(env, owner, Some(ChangeCause::Io(err)))?;
            return Err(ChangeError::NotCommitted(ChangeCause::Io(err)));
        }
        return Err(ChangeError::Uncertain(err));
    }
    if let Err(err) = env.root.sync_root() {
        return Err(ChangeError::Uncertain(err));
    }
    Ok(())
}

fn keyring_unchanged(env: &mut Env<'_>, previous_keyring: Option<&[u8]>) -> bool {
    match env.root.read_keyring() {
        Ok(on_disk) => on_disk.as_deref() == previous_keyring,
        Err(_) => false,
    }
}

impl Store {
    // Disk has committed. Lock whichever session is live on failure, without
    // re-entering rollback or deleting the newly committed native factor.
    pub(crate) fn after_commit<T>(
        &mut self,
        finish: impl FnOnce(&mut Store) -> Result<T, ChangeError>,
    ) -> Result<T, ChangeError> {
        let outcome = catch_unwind(AssertUnwindSafe(|| finish(self)));
        if !matches!(outcome, Ok(Ok(_))) {
            self.lock();
        }
        match outcome {
            Ok(result) => result,
            Err(payload) => resume_unwind(payload),
        }
    }
}

/// Runs step 7 for state, phone keys and the explicitly removed desktop item, if any.
/// Verifies deletion and raises the desktop version floor.
///
/// After listing entries and before the first deletion, this function re-reads the desktop floor
/// and the disk keyring. On a different keyring, a read error or a floor refusal, it deletes
/// nothing, skips raising the floor and returns the matching [`CleanupIssue`].
/// Raising the desktop floor still runs when a listing, deletion or verification fails, with a
/// floor error taking precedence. The caller locks `store` on failure. The next unlock's
/// cleanup retries state and phone keys. Native items require the original slot names.
pub(crate) fn finish_rekey_step_seven(
    store: &Store,
    env: &mut Env<'_>,
    retired: &mut Option<crate::keychain::ItemId>,
) -> Result<(), ChangeError> {
    let first_err = match run_cleanup_deletions(store, env, retired) {
        PlanStep::Abort(err) => return Err(ChangeError::Cleanup(map_cleanup_issue(err))),
        PlanStep::Done(err) => err.map(map_cleanup_issue),
    };
    finish_floor_only_step_seven(env, store.platform(), store.store_id(), store.generation())?;
    match first_err {
        Some(issue) => Err(ChangeError::Cleanup(issue)),
        None => Ok(()),
    }
}

/// Executes step 7 for `create` and `add`, deleting nothing and raising the desktop version floor.
pub(crate) fn finish_floor_only_step_seven(
    env: &mut Env<'_>,
    platform: Platform,
    store_id: StoreId,
    generation: u64,
) -> Result<(), ChangeError> {
    if platform == Platform::Desktop {
        if let Some(floor) = env.floor.as_deref_mut() {
            floor
                .raise(&store_id, generation)
                .map_err(|err| ChangeError::Cleanup(CleanupIssue::Floor(err)))?;
        }
    }
    Ok(())
}

fn map_cleanup_issue(err: CleanupError) -> CleanupIssue {
    match err {
        CleanupError::Locked => CleanupIssue::Locked,
        CleanupError::KeyringChanged => CleanupIssue::KeyringChanged,
        CleanupError::BelowFloor => CleanupIssue::BelowFloor,
        CleanupError::Io(e) | CleanupError::Sync(e) => CleanupIssue::Io(e),
        CleanupError::Keystore(e) => CleanupIssue::Keystore(e),
        CleanupError::StateStillPresent => CleanupIssue::StateStillPresent,
        CleanupError::AliasStillPresent => CleanupIssue::AliasStillPresent,
        CleanupError::Floor(e) => CleanupIssue::Floor(e),
    }
}
