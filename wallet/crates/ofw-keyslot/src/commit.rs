//! Atomic keyring commit, pre-rename rollback and post-commit deletion checks.

mod recovery;
mod rollback;

use std::collections::BTreeSet;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::change::{ChangeCause, ChangeError, CleanupIssue};
use crate::cleanup::{recheck_floor_and_disk, run_cleanup_deletions, CleanupError, PlanStep};
use crate::format::Platform;
use crate::keys::StoreId;
use crate::pending::{settle, Proof};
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
    pub(crate) enclave: Vec<crate::hardware::EnclaveKey>,
    /// Keys whose deletion failed or panicked. The record names them, and no call is repeated.
    pub(crate) enclave_kept: BTreeSet<String>,
    pub(crate) new_keychain: Option<crate::keychain::ItemId>,
    pub(crate) new_factor_aliases: Vec<String>,
    pub(crate) new_binding_alias: Option<String>,
    pub(crate) new_state_dir: Option<String>,
    pub(crate) wrote_temp: bool,
    /// The store whose `enclave-pending` record this change wrote.
    pub(crate) pending: Option<(Platform, StoreId)>,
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
                // The ownership guard needs only the public keyring and floor.
                if let Some(store) = owner.as_deref_mut() {
                    store.lock();
                }
                created.recover(env, owner.as_deref());
                resume_unwind(payload)
            }
        }
    }

    /// Deletes created artifacts only when [`verify_owner`] passes for `owner`.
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
        self.delete_native(env, owner, cause)
    }
}

/// Checks that the keyring on disk is byte for byte `previous_keyring`, deleting nothing on error.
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
pub(crate) fn verify_owner(env: &mut Env<'_>, owner: Option<&Store>) -> Result<(), ChangeError> {
    let Some(store) = owner else {
        return verify_disk_keyring(env, None);
    };
    store.check_desktop_floor(env)?;
    verify_disk_keyring(env, Some(&store.keyring().to_bytes()))
}

/// Executes design 24 "Files" step 5 (`write_temp`, `replace_keyring`, `sync_root`).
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

/// Runs step 7 for state, phone keys, pending Enclave keys and the explicitly removed desktop item.
pub(crate) fn finish_rekey_step_seven(
    store: &Store,
    env: &mut Env<'_>,
    retired: &mut crate::hardware::Retired,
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

/// Runs step 7 for `create` and `add`: settles `enclave-pending` and raises the floor.
pub(crate) fn finish_create_or_add_step_seven(
    store: &Store,
    env: &mut Env<'_>,
) -> Result<(), ChangeError> {
    let settled = settle_step_seven(store, env)?;
    finish_floor_only_step_seven(env, store.platform(), store.store_id(), store.generation())?;
    settled.map_err(|err| ChangeError::Cleanup(map_cleanup_issue(err)))
}

/// The outer error stops step 7 before any deletion. The inner one lets the floor raise run.
fn settle_step_seven(
    store: &Store,
    env: &mut Env<'_>,
) -> Result<Result<(), CleanupError>, ChangeError> {
    if store.platform() == Platform::Phone {
        return Ok(Ok(()));
    }
    match env.root.read_pending() {
        Ok(None) => return Ok(Ok(())),
        Err(err) => return Ok(Err(CleanupError::Io(err))),
        Ok(Some(_)) => {}
    }
    recheck_floor_and_disk(store, env)
        .map_err(|err| ChangeError::Cleanup(map_cleanup_issue(err)))?;
    Ok(settle(env, Proof::Keyring(store.keyring())))
}

/// Raises the desktop or Mac signer version floor during step 7.
pub(crate) fn finish_floor_only_step_seven(
    env: &mut Env<'_>,
    platform: Platform,
    store_id: StoreId,
    generation: u64,
) -> Result<(), ChangeError> {
    if platform.uses_floor() {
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
        CleanupError::PendingRecord => CleanupIssue::PendingRecord,
    }
}
