//! Wallet probe and keychain or password open flows.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    start, Keyring, MissingFloor, Password, Platform, RekeyClock, Root, SlotId, Start, Store,
};

use crate::dir_registry::{register, Folder};
use crate::erase_record::erase_pending;
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    password_slot_ids, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env,
    WalletProbe,
};
use crate::unlock_ops::{open_matching_password_slot, open_via_keychain_or_staging};
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// Inspects `dir` without unlocking, reporting whether the directory is empty or locked.
pub fn probe_wallet(
    dir: &Path,
    keychain: &dyn KeychainBackend,
) -> Result<WalletProbe, StorageError> {
    let mut root = match HardenedRoot::open_existing(dir.to_path_buf()) {
        Ok(root) => root,
        Err(StorageError::NotFound) => return Ok(WalletProbe::Empty),
        Err(err) => return Err(err),
    };
    if erase_pending(&root)? {
        return Ok(WalletProbe::ErasePending);
    }
    let Some(bytes) = root
        .read_keyring()
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?
    else {
        return Ok(WalletProbe::Empty);
    };
    let keyring = Keyring::parse(&bytes, Platform::Desktop)
        .map_err(|e| StorageError::KeyslotStart(ofw_keyslot::StartError::Format(e)))?;
    probe_locked_keyring(root.path(), &keyring, keychain)
}

fn probe_locked_keyring(
    dir: &Path,
    keyring: &Keyring,
    keychain: &dyn KeychainBackend,
) -> Result<WalletProbe, StorageError> {
    let store_id = keyring.header().store_id;
    let pw_slots = password_slot_ids(keyring);
    let coverage = probe_keychain_slots(dir, store_id, &pw_slots, keychain)?;
    let every_slot_has_its_item = |c: KeychainCoverage| c.items == pw_slots.len();
    Ok(WalletProbe::Locked {
        store_id,
        generation: keyring.header().generation,
        slot_count: keyring.slots().len(),
        has_keychain_unlock: coverage.is_some_and(|c| c.items > 0 || c.staged),
        has_fallback_password: coverage
            .filter(|&c| every_slot_has_its_item(c))
            .map(|_| false),
    })
}

/// How many password slots have their `pwslot` item, and whether the folder's staging item exists.
#[derive(Clone, Copy)]
struct KeychainCoverage {
    items: usize,
    staged: bool,
}

/// Checks each password slot's item and the folder's staging item by name. Returns `None` when
/// no keychain backend exists. The checks read no secret and list no service, so the listing cap
/// never applies.
fn probe_keychain_slots(
    dir: &Path,
    store_id: ofw_keyslot::StoreId,
    pw_slots: &[SlotId],
    keychain: &dyn KeychainBackend,
) -> Result<Option<KeychainCoverage>, StorageError> {
    if pw_slots.is_empty() {
        return Ok(Some(KeychainCoverage {
            items: 0,
            staged: false,
        }));
    }
    if !keychain.supports_floor() {
        return Ok(None);
    }
    let mut items = 0;
    for &slot_id in pw_slots {
        let account = pwslot_account(store_id, slot_id);
        items += usize::from(keychain.contains(KeychainDomain::UnlockSecret, &account)?);
    }
    let staging = staging_account_for_dir(dir)?;
    let staged = keychain.contains(KeychainDomain::UnlockSecret, &staging)?;
    Ok(Some(KeychainCoverage { items, staged }))
}

/// Sets a wallet folder's mode back to `0700` once the user confirms the repair.
///
/// Open, probe and erase refuse a folder whose mode changed with
/// [`StorageError::PermissionsChanged`]. The repair checks the owner, takes the lock and changes
/// the mode only through the locked descriptor. It requires a keyring that parses or a valid
/// erase record, so a folder without a wallet keeps its mode. A folder without the owner's search
/// bit gets the bit for this check, and gets its old mode back when the check fails. A folder
/// without both the read and the search bit opens no descriptor, so the repair refuses the folder.
pub fn repair_wallet_permissions(dir: &Path) -> Result<(), StorageError> {
    let mut root = HardenedRoot::open_any_mode(dir.to_path_buf())?;
    let granted = root.grant_owner_search()?;
    match holds_a_wallet(&mut root) {
        Ok(()) => root.set_private_mode(),
        Err(err) => {
            if let Some(prior) = granted {
                root.put_mode_back(prior)?;
            }
            Err(err)
        }
    }
}

/// Checks that the locked folder holds a valid erase record or a keyring that parses.
fn holds_a_wallet(root: &mut HardenedRoot) -> Result<(), StorageError> {
    if erase_pending(root)? {
        return Ok(());
    }
    let bytes = (root.read_keyring())
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?
        .ok_or(StorageError::NotFound)?;
    Keyring::parse(&bytes, Platform::Desktop)
        .map(drop)
        .map_err(|e| StorageError::KeyslotStart(ofw_keyslot::StartError::Format(e)))
}

/// Opens an existing wallet at `dir` using its keychain unlock secret (promoting staged secrets).
pub fn open_with_keychain(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    let (mut root, mut states, keyring) = start_existing_wallet(dir, keychain)?;
    let folder = Folder::of(root.path())?;
    let store = open_via_keychain_or_staging(
        &mut root,
        &mut states,
        &keyring,
        &folder.staging_account(),
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &folder, keychain)
}

/// Opens an existing wallet at `dir` using a user-supplied password.
pub fn open_with_password(
    dir: &Path,
    password: &Password,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    password.validate()?;
    let (mut root, mut states, keyring) = start_existing_wallet(dir, keychain)?;
    let folder = Folder::of(root.path())?;
    let (store, _) = open_matching_password_slot(
        &mut root,
        &mut states,
        &keyring,
        password,
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &folder, keychain)
}

fn start_existing_wallet(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
) -> Result<(HardenedRoot, WalletStates, Keyring), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    if erase_pending(&root)? {
        return Err(StorageError::ErasePending);
    }
    let mut states = WalletStates::new(
        root.path().to_path_buf(),
        root.dir_fd(),
        root.dev_ino(),
        RekeyClock::at_rekey(0, 0),
    );
    let start_res = with_desktop_env(&mut root, &mut states, keychain, |env| {
        start(env, Platform::Desktop)
    })
    .map_err(StorageError::KeyslotStart)?;
    match start_res {
        Start::Empty => Err(StorageError::NotFound),
        Start::Keyring(keyring) => {
            root.apply_time_machine_exclusion();
            Ok((root, states, keyring))
        }
    }
}

fn finish_open(
    mut root: HardenedRoot,
    mut states: WalletStates,
    mut store: Store,
    folder: &Folder,
    keychain: &mut dyn KeychainBackend,
) -> Result<OpenedWallet, StorageError> {
    let state_key = with_desktop_env(&mut root, &mut states, keychain, |env| store.state_key(env))
        .map_err(|_| StorageError::Locked)?;
    let adopt_res = states.adopt_state(store.state_gen(), &state_key);
    drop(state_key);
    adopt_res?;
    let registered = register(keychain, store.store_id(), folder);
    let staging = folder.staging_account();
    let issue = sweep_orphan_unlock_items(store.store_id(), &store.slot_ids(), &staging, keychain);
    let mut wallet = OpenedWallet::from_parts(root, states, store);
    wallet.keychain_issue = registered.or(issue);
    Ok(wallet)
}
