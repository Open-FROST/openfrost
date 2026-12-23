//! Native Enclave, keychain and filesystem rollback helpers for [`super::Created`].

use std::any::Any;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::Created;
use crate::change::{ChangeCause, ChangeError};
use crate::cleanup::CleanupError;
use crate::keychain::{DeletionIssue, ItemId};
use crate::pending::{discard_panic, settle_skipping, Proof};
use crate::platform::{Env, KeyError};
use crate::store::Store;

type PanicPayload = Box<dyn Any + Send>;

impl Created {
    pub(super) fn delete_native(
        &mut self,
        env: &mut Env<'_>,
        owner: Option<&Store>,
        cause: Option<ChangeCause>,
    ) -> Result<(), ChangeError> {
        let mut first_panic: Option<PanicPayload> = None;
        let mut enclave_err = self.delete_enclave_keys(env, &mut first_panic);
        let keychain_err = self.delete_keychain_item(env, &mut first_panic);
        self.settle_after_rollback(env, owner, &mut enclave_err, &mut first_panic);
        if let Some(payload) = first_panic {
            resume_unwind(payload);
        }
        if let Some((store, slot, salt, issue)) = keychain_err {
            return Err(ChangeError::KeychainRollback {
                store,
                slot,
                salt,
                issue,
                cause,
                enclave_pending: enclave_err.is_some(),
            });
        }
        match enclave_err {
            Some(issue) => Err(ChangeError::EnclaveRollback { issue, cause }),
            None => Ok(()),
        }
    }

    fn delete_enclave_keys(
        &mut self,
        env: &mut Env<'_>,
        first_panic: &mut Option<PanicPayload>,
    ) -> Option<CleanupError> {
        let mut first_err = None;
        let mut remaining = Vec::new();
        for key in std::mem::take(&mut self.enclave).into_iter().rev() {
            if !self.try_delete_enclave_key(env, &key, &mut first_err, first_panic) {
                remaining.push(key);
            }
        }
        remaining.reverse();
        self.enclave = remaining;
        first_err
    }

    fn try_delete_enclave_key(
        &mut self,
        env: &mut Env<'_>,
        key: &crate::hardware::EnclaveKey,
        first_err: &mut Option<CleanupError>,
        first_panic: &mut Option<PanicPayload>,
    ) -> bool {
        if self.enclave_kept.contains(&key.tag) {
            record_err(first_err, CleanupError::Keystore(KeyError::Unavailable));
            return false;
        }
        match catch_unwind(AssertUnwindSafe(|| key.delete_verified(env.keystore))) {
            Ok(Ok(())) => true,
            Ok(Err(err)) => {
                record_err(first_err, err);
                false
            }
            Err(payload) => {
                self.enclave_kept.insert(key.tag.clone());
                record_err(first_err, CleanupError::Keystore(KeyError::Unavailable));
                record_panic(first_panic, payload);
                false
            }
        }
    }

    fn delete_keychain_item(
        &mut self,
        env: &mut Env<'_>,
        first_panic: &mut Option<PanicPayload>,
    ) -> Option<(crate::StoreId, crate::SlotId, crate::Salt, DeletionIssue)> {
        let (store, slot, salt) = self.new_keychain?;
        let attempt = catch_unwind(AssertUnwindSafe(|| {
            crate::keychain_names(store, slot, salt).delete_verified(env.keystore)
        }));
        match attempt {
            Ok(Ok(())) => {
                self.new_keychain = None;
                None
            }
            Ok(Err(issue)) => Some((store, slot, salt, issue)),
            Err(payload) => {
                record_panic(first_panic, payload);
                None
            }
        }
    }

    /// Drops the record's entries that the old keyring names or whose keys rollback deleted.
    fn settle_after_rollback(
        &mut self,
        env: &mut Env<'_>,
        owner: Option<&Store>,
        enclave_err: &mut Option<CleanupError>,
        first_panic: &mut Option<PanicPayload>,
    ) {
        let Some((platform, store)) = self.pending else {
            return;
        };
        let proof = owner.map_or(Proof::NeverCommitted(platform, store), |owner| {
            Proof::Keyring(owner.keyring())
        });
        let mut skip = self.enclave_kept.clone();
        skip.extend(self.enclave.iter().map(|key| key.tag.clone()));
        let settled = catch_unwind(AssertUnwindSafe(|| settle_skipping(env, proof, &mut skip)));
        self.enclave_kept = skip;
        match settled {
            Ok(Ok(())) => {}
            Ok(Err(err)) => record_err(enclave_err, err),
            Err(payload) => {
                record_err(enclave_err, CleanupError::Keystore(KeyError::Unavailable));
                record_panic(first_panic, payload);
            }
        }
    }

    pub(super) fn delete_files_and_aliases(&mut self, env: &mut Env<'_>) {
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

    pub(super) fn has_retryable_native(&self) -> bool {
        let retryable_enclave = self
            .enclave
            .iter()
            .any(|key| !self.enclave_kept.contains(&key.tag));
        let has_keychain: Option<ItemId> = self.new_keychain;
        has_keychain.is_some() || retryable_enclave
    }
}

fn record_err(slot: &mut Option<CleanupError>, err: CleanupError) {
    if slot.is_none() {
        *slot = Some(err);
    }
}

fn record_panic(slot: &mut Option<PanicPayload>, payload: PanicPayload) {
    if slot.is_none() {
        *slot = Some(payload);
    } else {
        discard_panic(payload);
    }
}
