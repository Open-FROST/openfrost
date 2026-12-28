//! Enclave key erasure for the caller's erase of a whole store.

use std::collections::BTreeSet;

use super::settle::{delete_entry_catching, record_err, settle, Proof};
use super::types::PendingEntry;
use crate::cleanup::CleanupError;
use crate::format::{FactorParams, Keyring, Platform};
use crate::hardware::FactorId;
use crate::platform::{Env, Keystore};

/// Deletes and verifies the Enclave keys of the store that a readable `keyring` names.
///
/// This is the only function here that deletes live keys. Call it only while the caller's own
/// durable erase record is in place, before removing `keyring`. It deletes the keyring's binding
/// key and Touch ID keys, then each key in a valid `enclave-pending` of the same platform and store,
/// and then the record. Of any other record it only deletes the file. On an error the caller keeps
/// its erase record and calls again. A repeated call is safe.
///
/// Without a `keyring` that parses, it deletes **no** Enclave key, only `enclave-pending`, so that
/// [`crate::Store::create`] can follow. The record alone doesn't prove which store is erased, and
/// another copy may need its keys. The keys of an interrupted create can then stay in the Enclave
/// without use, and the app must tell the user so. If reading `keyring` fails, nothing changes.
///
/// On [`Platform::Desktop`] the caller must first hold the ownership proof that design 24's Erase
/// rule demands for `pwslot` items, because copies of a wallet share these keys.
pub fn erase_enclave_keys(env: &mut Env<'_>, platform: Platform) -> Result<(), CleanupError> {
    if platform == Platform::Phone {
        return Ok(());
    }
    let bytes = env.root.read_keyring().map_err(CleanupError::Io)?;
    let Some(keyring) = bytes.and_then(|bytes| Keyring::parse(&bytes, platform).ok()) else {
        return env.root.delete_pending().map_err(CleanupError::Io);
    };
    let mut first_err = None;
    erase_keyring_entries(env.keystore, &keyring, &mut first_err);
    match settle(env, Proof::Erase(platform, keyring.header().store_id)) {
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
