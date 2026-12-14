//! Desktop `ofw-keyslot` environment wiring, slot-opening loops and re-authentication helpers.

#![forbid(unsafe_code)]

use ofw_keyslot::{
    Fresh, Inputs, Keyring, MissingFloor, OpenError, Password, SlotId, Store, VersionFloor,
};
use ofw_secret::Secret;

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::floor::KeychainFloor;
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::keychain_enroll::promote_verified;
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    map_open_err, password_slot_ids, secret_32_to_password, with_desktop_env, Reauth,
};
use crate::StorageError;

/// Orders password slots so slots without a matching keychain `pwslot` are tried first.
pub(crate) fn order_password_slots(keyring: &Keyring, kc: &dyn KeychainBackend) -> Vec<SlotId> {
    let store_id = keyring.header().store_id;
    let accts = if kc.supports_floor() {
        kc.list_accounts(KeychainDomain::UnlockSecret)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (mut non_kc, mut with_kc) = (Vec::new(), Vec::new());
    for slot_id in password_slot_ids(keyring) {
        if accts
            .iter()
            .any(|a| a == &pwslot_account(store_id, slot_id))
        {
            with_kc.push(slot_id);
        } else {
            non_kc.push(slot_id);
        }
    }
    non_kc.extend(with_kc);
    non_kc
}

fn try_open_slot(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    slot_id: SlotId,
    pwd: &Password,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
) -> Result<Option<Store>, StorageError> {
    let inputs = Inputs {
        password: Some(pwd),
    };
    match with_desktop_env(root, states, kc, |env| {
        Store::open(env, keyring, slot_id, &inputs, missing)
    }) {
        Ok((store, _)) => confirm_floor(&store, kc).map(|()| Some(store)),
        Err(OpenError::WrapFailed) => Ok(None),
        Err(err) => Err(map_open_err(err)),
    }
}

/// Refuses a store whose floor rose above its generation while the store opened. The floor raise
/// keeps the higher value, so another copy committed a newer generation, and this copy is stale.
fn confirm_floor(store: &Store, kc: &mut dyn KeychainBackend) -> Result<(), StorageError> {
    if !kc.supports_floor() {
        return Ok(());
    }
    let floor = KeychainFloor::new(kc).read(&store.store_id());
    match floor.map_err(|err| map_open_err(OpenError::FloorUnreadable(err)))? {
        Some(floor) if floor > store.generation() => Err(StorageError::BelowFloor),
        _ => Ok(()),
    }
}

/// Attempts opening any single-factor password slot in `keyring` with `pwd`.
pub(crate) fn open_matching_password_slot(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    pwd: &Password,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
) -> Result<(Store, SlotId), StorageError> {
    let slots = order_password_slots(keyring, kc);
    if slots.is_empty() {
        return Err(StorageError::UnsupportedFactor);
    }
    for slot_id in slots {
        if let Some(store) = try_open_slot(root, states, keyring, slot_id, pwd, kc, missing)? {
            return Ok((store, slot_id));
        }
    }
    Err(StorageError::WrongCredentials)
}

/// Reads a keychain secret and turns the secret into a slot password. A missing item or a value of
/// the wrong length gives `None`.
pub(crate) fn load_kc_pwd(
    kc: &dyn KeychainBackend,
    acct: &str,
) -> Result<Option<(Secret, Password)>, StorageError> {
    let Some(sec) = kc.get(KeychainDomain::UnlockSecret, acct)? else {
        return Ok(None);
    };
    if sec.len() != UNLOCK_SECRET_LEN {
        return Ok(None);
    }
    let pwd = secret_32_to_password(&sec)?;
    Ok(Some((sec, pwd)))
}

/// Tries every live `pwslot.<store>.<slot>` item of `keyring`'s password slots in keyring order.
pub(crate) fn try_live_pwslots(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
    saw_mismatch: &mut bool,
) -> Result<Option<Store>, StorageError> {
    let store_id = keyring.header().store_id;
    for slot_id in password_slot_ids(keyring) {
        let Some((_, pwd)) = load_kc_pwd(kc, &pwslot_account(store_id, slot_id))? else {
            continue;
        };
        if let Some(store) = try_open_slot(root, states, keyring, slot_id, &pwd, kc, missing)? {
            return Ok(Some(store));
        }
        *saw_mismatch = true;
    }
    Ok(None)
}

/// Opens a keyring via live `pwslot.*` items or recovers and promotes a staged keychain secret.
pub(crate) fn open_via_keychain_or_staging(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    staging_acct: &str,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
) -> Result<Store, StorageError> {
    let mut saw_mismatch = false;
    if let Some(store) = try_live_pwslots(root, states, keyring, kc, missing, &mut saw_mismatch)? {
        return Ok(store);
    }
    if let Some(store) = recover_staged(root, states, keyring, staging_acct, kc, missing)? {
        return Ok(store);
    }
    Err(if saw_mismatch {
        StorageError::WrongCredentials
    } else {
        StorageError::NoKeychainSlot
    })
}

/// Opens a slot with the staged secret of a create that stopped before promotion. It deletes the
/// staging item when no password slot of this keyring can match the item.
fn recover_staged(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    staging_acct: &str,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
) -> Result<Option<Store>, StorageError> {
    let Some((staged, pwd)) = load_kc_pwd(kc, staging_acct)? else {
        return Ok(None);
    };
    match open_matching_password_slot(root, states, keyring, &pwd, kc, missing) {
        Ok((store, slot_id)) => {
            promote_recovered(kc, store.store_id(), slot_id, staging_acct, &staged)?;
            Ok(Some(store))
        }
        Err(err @ (StorageError::WrongCredentials | StorageError::UnsupportedFactor)) => {
            let _ = kc.delete(KeychainDomain::UnlockSecret, staging_acct);
            match err {
                StorageError::UnsupportedFactor => Err(err),
                _ => Ok(None),
            }
        }
        Err(err) => Err(err),
    }
}

/// Promotes a recovered staged secret. A failed staging deletion needs no report here, because the
/// open's sweep deletes the staging item again and reports that failure.
fn promote_recovered(
    kc: &mut dyn KeychainBackend,
    store_id: ofw_keyslot::StoreId,
    slot_id: SlotId,
    staging_acct: &str,
    staged: &Secret,
) -> Result<(), StorageError> {
    let promoted = pwslot_account(store_id, slot_id);
    promote_verified(kc, &promoted, staging_acct, staged)
        .map(drop)
        .map_err(StorageError::from)
}

fn try_reauth_slot(
    store: &mut Store,
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    slot_id: SlotId,
    pwd: &Password,
    kc: &mut dyn KeychainBackend,
) -> Result<Option<Fresh>, StorageError> {
    let inputs = Inputs {
        password: Some(pwd),
    };
    match with_desktop_env(root, states, kc, |env| {
        store.reauthenticate(env, slot_id, &inputs)
    }) {
        Ok(fresh) => Ok(Some(fresh)),
        Err(OpenError::WrapFailed) => Ok(None),
        Err(err) => Err(map_open_err(err)),
    }
}

/// Re-authenticates an unlocked store using either a keychain secret or a user password.
pub(crate) fn reauth_store(
    store: &mut Store,
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    reauth: Reauth<'_>,
    kc: &mut dyn KeychainBackend,
) -> Result<Fresh, StorageError> {
    match reauth {
        Reauth::Keychain => reauth_keychain(store, root, states, kc),
        Reauth::Password(pwd) => reauth_password(store, root, states, pwd, kc),
    }
}

fn reauth_keychain(
    store: &mut Store,
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    kc: &mut dyn KeychainBackend,
) -> Result<Fresh, StorageError> {
    let (store_id, slots) = (store.store_id(), password_slot_ids(store.keyring()));
    let mut saw_mismatch = false;
    for slot_id in slots {
        let Some((_, pwd)) = load_kc_pwd(kc, &pwslot_account(store_id, slot_id))? else {
            continue;
        };
        if let Some(fresh) = try_reauth_slot(store, root, states, slot_id, &pwd, kc)? {
            return Ok(fresh);
        }
        saw_mismatch = true;
    }
    Err(if saw_mismatch {
        StorageError::WrongCredentials
    } else {
        StorageError::NoKeychainSlot
    })
}

fn reauth_password(
    store: &mut Store,
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    pwd: &Password,
    kc: &mut dyn KeychainBackend,
) -> Result<Fresh, StorageError> {
    let ordered = order_password_slots(store.keyring(), kc);
    if ordered.is_empty() {
        return Err(StorageError::UnsupportedFactor);
    }
    for slot_id in ordered {
        if let Some(fresh) = try_reauth_slot(store, root, states, slot_id, pwd, kc)? {
            return Ok(fresh);
        }
    }
    Err(StorageError::WrongCredentials)
}
