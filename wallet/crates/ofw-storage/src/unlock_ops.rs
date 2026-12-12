//! Desktop `ofw-keyslot` environment wiring, slot-opening loops and re-authentication helpers.

#![forbid(unsafe_code)]

use ofw_keyslot::{
    Env, Fresh, Inputs, Keyring, MissingFloor, NoKeystore, OpenError, Password, SlotId, Store,
};
use ofw_secret::Secret;

use crate::entropy::UNLOCK_SECRET_LEN;
use crate::floor::KeychainFloor;
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{is_password_slot, map_open_err, secret_32_to_password, Reauth};
use crate::StorageError;

/// Runs `f` with a desktop `ofw_keyslot::Env` wired to `root`, `states` and optional floor.
pub(crate) fn with_desktop_env<T>(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keychain: &mut dyn KeychainBackend,
    f: impl FnOnce(&mut Env<'_>) -> T,
) -> T {
    let mut ks = NoKeystore;
    if keychain.supports_floor() {
        let mut floor = KeychainFloor::new(keychain);
        let mut env = Env {
            root,
            keystore: &mut ks,
            states,
            floor: Some(&mut floor),
        };
        f(&mut env)
    } else {
        let mut env = Env {
            root,
            keystore: &mut ks,
            states,
            floor: None,
        };
        f(&mut env)
    }
}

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
    for slot in keyring
        .slots()
        .iter()
        .filter(|s| is_password_slot(keyring, s.id))
    {
        let acct = pwslot_account(store_id, slot.id);
        if accts.iter().any(|a| a == &acct) {
            with_kc.push(slot.id);
        } else {
            non_kc.push(slot.id);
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
        Ok((store, _)) => Ok(Some(store)),
        Err(OpenError::WrapFailed) => Ok(None),
        Err(err) => Err(map_open_err(err)),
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

fn load_kc_pwd(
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

fn try_live_pwslots(
    root: &mut HardenedRoot,
    states: &mut WalletStates,
    keyring: &Keyring,
    kc: &mut dyn KeychainBackend,
    missing: MissingFloor,
    saw_mismatch: &mut bool,
) -> Result<Option<Store>, StorageError> {
    let store_id = keyring.header().store_id;
    for slot in keyring
        .slots()
        .iter()
        .filter(|s| is_password_slot(keyring, s.id))
    {
        let Some((_, pwd)) = load_kc_pwd(kc, &pwslot_account(store_id, slot.id))? else {
            continue;
        };
        if let Some(store) = try_open_slot(root, states, keyring, slot.id, &pwd, kc, missing)? {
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
    if let Some((staged, pwd)) = load_kc_pwd(kc, staging_acct)? {
        match open_matching_password_slot(root, states, keyring, &pwd, kc, missing) {
            Ok((store, slot_id)) => {
                let promoted = pwslot_account(store.store_id(), slot_id);
                kc.set(KeychainDomain::UnlockSecret, &promoted, staged.as_bytes())?;
                let _ = kc.delete(KeychainDomain::UnlockSecret, staging_acct);
                return Ok(store);
            }
            Err(StorageError::WrongCredentials) => {}
            Err(err) => return Err(err),
        }
    }
    Err(if saw_mismatch {
        StorageError::WrongCredentials
    } else {
        StorageError::NoKeychainSlot
    })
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
    let (store_id, slots) = (store.store_id(), store.slot_ids());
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
