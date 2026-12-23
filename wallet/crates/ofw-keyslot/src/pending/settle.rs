//! Settlement of `enclave-pending`: deletes only the recorded keys that a [`Proof`] retires.

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::types::{PendingEntry, PendingKind, PendingOrigin, PendingRecord};
use crate::cleanup::CleanupError;
use crate::format::{FactorKind, Keyring, Platform};
use crate::hardware::FactorId;
use crate::keys::StoreId;
use crate::platform::{Env, KeyError, Keystore};

/// Why a recorded key that settlement deletes is no longer needed.
///
/// A missing keyring is no proof. A moved or half-restored keyring can still need its keys.
#[derive(Clone, Copy)]
pub(crate) enum Proof<'a> {
    /// This authenticated keyring is durable on disk, so it retires every key that it doesn't name.
    Keyring(&'a Keyring),
    /// This process drew the store id in a create that never reached the rename.
    NeverCommitted(Platform, StoreId),
    /// The caller erases the store. The id comes from the keyring, when one can be read.
    Erase(Platform, Option<StoreId>),
}

impl Proof<'_> {
    fn covers(self, record: &PendingRecord) -> bool {
        let (platform, store) = (record.platform(), record.store_id());
        match self {
            Self::Keyring(kr) => kr.header().platform == platform && kr.header().store_id == store,
            Self::NeverCommitted(p, id) => {
                p == platform && id == store && record.origin() == PendingOrigin::Create
            }
            Self::Erase(p, id) => p == platform && id.is_none_or(|id| id == store),
        }
    }

    fn live_tags(self) -> BTreeSet<String> {
        match self {
            Self::Keyring(keyring) => live_enclave_tags(keyring),
            Self::NeverCommitted(..) | Self::Erase(..) => BTreeSet::new(),
        }
    }
}

/// Settles `enclave-pending` under `proof`. An absent record is already settled.
pub(crate) fn settle(env: &mut Env<'_>, proof: Proof<'_>) -> Result<(), CleanupError> {
    settle_skipping(env, proof, &mut BTreeSet::new())
}

/// Settles `enclave-pending`, but keeps the entries in `skip` without another call. A tag whose
/// deletion panics here joins `skip`, so recovery never repeats that call.
pub(crate) fn settle_skipping(
    env: &mut Env<'_>,
    proof: Proof<'_>,
    skip: &mut BTreeSet<String>,
) -> Result<(), CleanupError> {
    let Some(bytes) = env.root.read_pending().map_err(CleanupError::Io)? else {
        return Ok(());
    };
    let record = PendingRecord::parse(&bytes).map_err(|_| CleanupError::PendingRecord)?;
    if !proof.covers(&record) {
        return Err(CleanupError::PendingRecord);
    }
    let (remaining, mut first_err) =
        process_entries(env.keystore, record.entries(), &proof.live_tags(), skip);
    if remaining.len() < record.entries().len() {
        persist_shrink(env, &record, remaining, &mut first_err);
    }
    first_err.map_or(Ok(()), Err)
}

fn process_entries(
    keys: &mut dyn Keystore,
    entries: &[PendingEntry],
    live_tags: &BTreeSet<String>,
    skip: &mut BTreeSet<String>,
) -> (Vec<PendingEntry>, Option<CleanupError>) {
    let mut remaining = Vec::new();
    let mut first_err = None;
    let bindings = entries.iter().filter(|e| e.is_binding_tag());
    let factors = entries.iter().filter(|e| !e.is_binding_tag());
    for entry in bindings.chain(factors) {
        if live_tags.contains(entry.tag()) {
            continue;
        }
        if skip.contains(entry.tag()) {
            remaining.push(entry.clone());
        } else if let Err(err) = delete_entry_catching(keys, entry, skip) {
            record_err(&mut first_err, err);
            remaining.push(entry.clone());
        }
    }
    (remaining, first_err)
}

fn persist_shrink(
    env: &mut Env<'_>,
    original: &PendingRecord,
    mut remaining: Vec<PendingEntry>,
    first_err: &mut Option<CleanupError>,
) {
    let write_res = if remaining.is_empty() {
        env.root.delete_pending()
    } else {
        remaining.sort_by(|a, b| a.tag().as_bytes().cmp(b.tag().as_bytes()));
        let smaller = PendingRecord::new(
            original.platform(),
            original.store_id(),
            original.origin(),
            remaining,
        )
        .expect("subset of valid entries stays valid");
        env.root.write_pending(&smaller.to_bytes())
    };
    if let Err(err) = write_res {
        record_err(first_err, CleanupError::Io(err));
    }
}

/// Collects every Enclave tag named by `keyring`: its binding tag on platform 3 and every Touch ID
/// factor tag across all slots.
pub(crate) fn live_enclave_tags(keyring: &Keyring) -> BTreeSet<String> {
    let mut tags = BTreeSet::new();
    #[cfg(feature = "mac-signer")]
    if keyring.header().platform == Platform::MacSigner {
        tags.insert(crate::hardware::binding::mac_tag(
            keyring.header().binding_id,
        ));
    }
    for slot in keyring.slots() {
        for entry in &slot.entries {
            if entry.kind == FactorKind::TouchId {
                let tag = FactorId::new(keyring.header(), slot.id, entry.salt).touch_id_tag();
                tags.insert(tag);
            }
        }
    }
    tags
}

/// Deletes one pending entry and verifies absence. A panicking adapter adds the tag to `panicked`.
pub(super) fn delete_entry_catching(
    keys: &mut dyn Keystore,
    entry: &PendingEntry,
    panicked: &mut BTreeSet<String>,
) -> Result<(), CleanupError> {
    match catch_unwind(AssertUnwindSafe(|| delete_entry_verified(keys, entry))) {
        Ok(res) => res,
        Err(payload) => {
            discard_panic(payload);
            panicked.insert(entry.tag().to_string());
            Err(CleanupError::Keystore(KeyError::Unavailable))
        }
    }
}

/// Deletes one pending Enclave key and confirms `public_key(tag)` answers `NotFound`.
fn delete_entry_verified(
    keys: &mut dyn Keystore,
    entry: &PendingEntry,
) -> Result<(), CleanupError> {
    let adapter = keys
        .enclave()
        .ok_or(CleanupError::Keystore(KeyError::Unavailable))?;
    let pk = match entry.kind() {
        PendingKind::Retiring => *entry.pk(),
        PendingKind::Created => match adapter.public_key(entry.tag()) {
            Ok(pk) => pk,
            Err(KeyError::NotFound) => return Ok(()),
            Err(err) => return Err(CleanupError::Keystore(err)),
        },
    };
    match adapter.delete(entry.tag(), &pk) {
        Ok(()) | Err(KeyError::NotFound) => {}
        Err(err) => return Err(CleanupError::Keystore(err)),
    }
    match adapter.public_key(entry.tag()) {
        Err(KeyError::NotFound) => Ok(()),
        Ok(_) => Err(CleanupError::AliasStillPresent),
        Err(err) => Err(CleanupError::Keystore(err)),
    }
}

/// Drops a caught panic payload under two guards so a panicking destructor cannot unwind further.
pub(crate) fn discard_panic(payload: Box<dyn std::any::Any + Send>) {
    if let Err(nested) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        if let Err(recurring) = catch_unwind(AssertUnwindSafe(|| drop(nested))) {
            std::mem::forget(recurring);
        }
    }
}

pub(super) fn record_err(slot: &mut Option<CleanupError>, err: CleanupError) {
    if slot.is_none() {
        *slot = Some(err);
    }
}
