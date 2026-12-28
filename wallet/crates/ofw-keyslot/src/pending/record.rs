//! Recording, capacity checks, empty-root classification and invalid-record forgetting.

use std::collections::BTreeMap;

use super::format::MAX_PENDING_ENTRIES;
use super::types::{PendingEntry, PendingKind, PendingOrigin, PendingRecord};
use crate::change::{ChangeCause, ChangeError, NewFactor, NewSlot, PendingRecordIssue};
use crate::cleanup::CleanupError;
use crate::format::Platform;
use crate::keys::StoreId;
use crate::platform::{Env, Root};
use crate::start::PendingRecordState;
use crate::store::{Fresh, Store};

/// Pre-checks that any existing pending record is valid for `(platform, store_id)` and that adding
/// `retiring` plus `extra_creates` new entries stays within [`MAX_PENDING_ENTRIES`].
pub(crate) fn check_capacity(
    root: &mut dyn Root,
    platform: Platform,
    store_id: StoreId,
    retiring: &[PendingEntry],
    extra_creates: usize,
) -> Result<(), ChangeCause> {
    let mut merged = load_merged(root, platform, store_id)?;
    for entry in retiring {
        insert_entry(&mut merged, entry.clone());
    }
    if merged.len().saturating_add(extra_creates) > MAX_PENDING_ENTRIES {
        return Err(ChangeCause::PendingBacklog);
    }
    Ok(())
}

/// Merges `new_entries` into the root's record, ready to write.
pub(crate) fn merged_record(
    root: &mut dyn Root,
    platform: Platform,
    store_id: StoreId,
    origin: PendingOrigin,
    new_entries: Vec<PendingEntry>,
) -> Result<PendingRecord, ChangeCause> {
    let mut merged = load_merged(root, platform, store_id)?;
    for entry in new_entries {
        insert_entry(&mut merged, entry);
    }
    if merged.len() > MAX_PENDING_ENTRIES {
        return Err(ChangeCause::PendingBacklog);
    }
    PendingRecord::new(platform, store_id, origin, merged.into_values().collect())
        .map_err(|_| ChangeCause::PendingRecord)
}

fn load_merged(
    root: &mut dyn Root,
    platform: Platform,
    store_id: StoreId,
) -> Result<BTreeMap<String, PendingEntry>, ChangeCause> {
    let Some(bytes) = root.read_pending().map_err(ChangeCause::Io)? else {
        return Ok(BTreeMap::new());
    };
    let record = PendingRecord::parse(&bytes).map_err(|_| ChangeCause::PendingRecord)?;
    if record.platform() != platform || record.store_id() != store_id {
        return Err(ChangeCause::PendingRecord);
    }
    let mut map = BTreeMap::new();
    for entry in record.entries() {
        map.insert(entry.tag().to_string(), entry.clone());
    }
    Ok(map)
}

fn insert_entry(map: &mut BTreeMap<String, PendingEntry>, entry: PendingEntry) {
    let tag = entry.tag().to_string();
    match map.get(&tag) {
        Some(existing)
            if existing.kind() == PendingKind::Retiring && entry.kind() == PendingKind::Created => {
        }
        _ => {
            map.insert(tag, entry);
        }
    }
}

/// Classifies an `enclave-pending` file found in a root with no `keyring`.
pub(crate) fn classify_empty_root(bytes: &[u8], platform: Platform) -> PendingRecordState {
    match PendingRecord::parse(bytes) {
        Ok(rec) if rec.platform() == platform => match rec.origin() {
            PendingOrigin::Create => PendingRecordState::Create {
                entries: rec.entries().len(),
            },
            PendingOrigin::Change => PendingRecordState::Change {
                entries: rec.entries().len(),
            },
        },
        _ => PendingRecordState::Invalid,
    }
}

/// Pre-checks pending capacity before `Store::add` creates any key or credential.
pub(crate) fn prepare_add_pending(
    store: &Store,
    root: &mut dyn Root,
    slot: &NewSlot<'_>,
) -> Result<(), ChangeError> {
    if slot_has_touch_id(slot) {
        check_capacity(root, store.platform(), store.store_id(), &[], 1)
            .map_err(ChangeError::NotCommitted)?;
    }
    Ok(())
}

/// Checks capacity and writes retiring Enclave entries before a re-key stages anything.
pub(crate) fn prepare_rekey_pending(
    store: &Store,
    root: &mut dyn Root,
    retired: &crate::hardware::Retired,
    enroll_new: Option<&NewSlot<'_>>,
) -> Result<bool, ChangeError> {
    let retiring = retired.pending_entries();
    let extra = usize::from(is_mac_signer(store.platform()))
        + usize::from(enroll_new.is_some_and(slot_has_touch_id));
    if !retiring.is_empty() || extra > 0 {
        check_capacity(root, store.platform(), store.store_id(), &retiring, extra)
            .map_err(ChangeError::NotCommitted)?;
    }
    if retiring.is_empty() {
        return Ok(false);
    }
    let (platform, id) = (store.platform(), store.store_id());
    let record = merged_record(root, platform, id, PendingOrigin::Change, retiring)
        .map_err(ChangeError::NotCommitted)?;
    root.write_pending(&record.to_bytes())
        .map_err(|err| ChangeError::NotCommitted(ChangeCause::Io(err)))?;
    Ok(true)
}

fn slot_has_touch_id(slot: &NewSlot<'_>) -> bool {
    slot.factors
        .iter()
        .any(|factor| matches!(factor, NewFactor::TouchId))
}

fn is_mac_signer(platform: Platform) -> bool {
    #[cfg(feature = "mac-signer")]
    if platform == Platform::MacSigner {
        return true;
    }
    let _ = platform;
    false
}

/// Refuses [`Store::create`] in a root that holds a record but no keyring, and deletes nothing.
///
/// Neither origin proves the recorded keys unused: the keyring that names them can be missing for
/// a while. Even the caller's erase then deletes only the record.
pub(crate) fn refuse_recorded_root(
    env: &mut Env<'_>,
    platform: Platform,
) -> Result<(), ChangeError> {
    if platform == Platform::Phone {
        return Ok(());
    }
    let read = env.root.read_pending();
    let Some(bytes) = read.map_err(|e| ChangeError::NotCommitted(ChangeCause::Io(e)))? else {
        return Ok(());
    };
    Err(ChangeError::PendingRecord(
        match classify_empty_root(&bytes, platform) {
            PendingRecordState::Create { .. } => PendingRecordIssue::FromCreate,
            PendingRecordState::Change { .. } => PendingRecordIssue::FromChange,
            PendingRecordState::Invalid => PendingRecordIssue::Invalid,
        },
    ))
}

impl Store {
    /// Deletes an **invalid** `enclave-pending` record from this store's root, refusing a valid
    /// record that belongs to this store.
    ///
    /// Requires a live session, a matching [`Fresh`] unlock proof and an unchanged keyring on
    /// disk. The app must warn the user that older Enclave keys may remain when forgetting a
    /// damaged or foreign record.
    pub fn forget_pending_record(
        &mut self,
        env: &mut Env<'_>,
        fresh: Fresh,
    ) -> Result<(), ChangeError> {
        self.require_live_session(env)?;
        self.require_fresh(&fresh)?;
        self.require_on_disk(env)?;
        let Some(bytes) = env
            .root
            .read_pending()
            .map_err(|e| ChangeError::NotCommitted(ChangeCause::Io(e)))?
        else {
            return Ok(());
        };
        let valid_here = PendingRecord::parse(&bytes)
            .is_ok_and(|r| r.platform() == self.platform() && r.store_id() == self.store_id());
        if valid_here {
            return Err(ChangeError::NotCommitted(ChangeCause::ValidPendingRecord));
        }
        env.root
            .delete_pending()
            .map_err(|e| ChangeError::NotCommitted(ChangeCause::Io(e)))?;
        if self.cleanup_issue() == Some(CleanupError::PendingRecord) {
            self.set_cleanup_issue(None);
        }
        Ok(())
    }
}
