//! Enclave key erasure for the caller's erase of a whole store.

use std::collections::BTreeSet;

use super::settle::{delete_entry_catching, record_err, settle, Proof};
use super::types::PendingEntry;
use crate::cleanup::CleanupError;
use crate::format::{FactorParams, Keyring, Platform};
use crate::hardware::FactorId;
use crate::platform::{Env, Keystore};

/// Deletes and verifies every Enclave key that `keyring` or `enclave-pending` names.
///
/// This is the only function here that deletes live keys. Call it only while the caller's own
/// durable erase record is in place, before removing `keyring`. It deletes the keyring's binding
/// key and Touch ID keys, then each key in a valid `enclave-pending`, and then the record. It acts
/// on no entry of a record that is invalid or belongs to another store, and only deletes that
/// file. A `keyring` that doesn't parse names no key, so its keys stay unless the record lists
/// them. On an error the caller keeps its erase record and calls again. A repeated call is safe.
///
/// On [`Platform::Desktop`] the caller must first hold the ownership proof that design 24's Erase
/// rule demands for `pwslot` items, because copies of a wallet share these keys.
pub fn erase_enclave_keys(env: &mut Env<'_>, platform: Platform) -> Result<(), CleanupError> {
    if platform == Platform::Phone {
        return Ok(());
    }
    let bytes = env.root.read_keyring().map_err(CleanupError::Io)?;
    let keyring = bytes.and_then(|bytes| Keyring::parse(&bytes, platform).ok());
    let mut first_err = None;
    if let Some(kr) = &keyring {
        erase_keyring_entries(env.keystore, kr, &mut first_err);
    }
    let store = keyring.map(|kr| kr.header().store_id);
    match settle(env, Proof::Erase(platform, store)) {
        // An invalid record authorizes nothing, and a settled one can leave its `.tmp` behind.
        Ok(()) | Err(CleanupError::PendingRecord) => {
            if let Err(err) = env.root.delete_pending() {
                record_err(&mut first_err, CleanupError::Io(err));
            }
        }
        Err(err) => record_err(&mut first_err, err),
    }
    first_err.map_or(Ok(()), Err)
}

fn erase_keyring_entries(
    keys: &mut dyn Keystore,
    kr: &Keyring,
    first_err: &mut Option<CleanupError>,
) {
    let mut entries = Vec::new();
    #[cfg(feature = "mac-signer")]
    if kr.header().platform == Platform::MacSigner {
        let tag = crate::hardware::binding::mac_tag(kr.header().binding_id);
        entries.push(PendingEntry::created(tag));
    }
    for slot in kr.slots() {
        for entry in &slot.entries {
            if let FactorParams::TouchId { enclave_pk } = entry.params {
                let tag = FactorId::new(kr.header(), slot.id, entry.salt).touch_id_tag();
                entries.push(PendingEntry::retiring(tag, enclave_pk));
            }
        }
    }
    for entry in &entries {
        if let Err(err) = delete_entry_catching(keys, entry, &mut BTreeSet::new()) {
            record_err(first_err, err);
        }
    }
}
