//! Wallet probe and keychain or password open flows.

#![forbid(unsafe_code)]

use std::path::Path;

use ofw_keyslot::{
    Keyring, MissingFloor, Password, Platform, RekeyClock, Root, SlotId, StartError, Store,
};

use crate::erase_record::erase_pending;
use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain};
use crate::root::HardenedRoot;
use crate::states::WalletStates;
use crate::unlock::{
    password_slot_ids, staging_account_for_dir, sweep_orphan_unlock_items, with_desktop_env,
    WalletProbe,
};
use crate::unlock_ops::{open_matching_password_slot, open_via_keychain};
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// Inspects `dir` without unlocking, including partial restores and pending erases.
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
    let keyring = match read_for_open(&mut root) {
        Ok(keyring) => keyring,
        Err(StorageError::NotFound) => return Ok(WalletProbe::Empty),
        Err(StorageError::NeedsRecovery) => return Ok(WalletProbe::NeedsRecovery),
        Err(err) => return Err(err),
    };
    probe_locked_keyring(&keyring, keychain)
}

fn probe_locked_keyring(
    keyring: &Keyring,
    keychain: &dyn KeychainBackend,
) -> Result<WalletProbe, StorageError> {
    let store_id = keyring.header().store_id;
    let pw_slots = password_slot_ids(keyring);
    let live_items = probe_keychain_slots(store_id, &pw_slots, keychain)?;
    Ok(WalletProbe::Locked {
        store_id,
        generation: keyring.header().generation,
        slot_count: keyring.slots().len(),
        has_keychain_unlock: live_items.is_some_and(|items| items > 0),
        has_fallback_password: live_items
            .filter(|&items| items == pw_slots.len())
            .map(|_| false),
    })
}

/// Checks each password slot's live `pwslot` item by name. Returns `None` when no keychain
/// backend exists. The checks read no secret and list no service, so the listing cap never
/// applies. A leftover staging item never counts as keychain unlock.
fn probe_keychain_slots(
    store_id: ofw_keyslot::StoreId,
    pw_slots: &[SlotId],
    keychain: &dyn KeychainBackend,
) -> Result<Option<usize>, StorageError> {
    if pw_slots.is_empty() {
        return Ok(Some(0));
    }
    if !keychain.supports_floor() {
        return Ok(None);
    }
    let mut items = 0;
    for &slot_id in pw_slots {
        let account = pwslot_account(store_id, slot_id);
        items += usize::from(keychain.contains(KeychainDomain::UnlockSecret, &account)?);
    }
    Ok(Some(items))
}

/// Clears the group, other and special bits of a wallet folder once the user confirms the repair.
///
/// Open, probe and erase refuse a folder whose mode changed with
/// [`StorageError::PermissionsChanged`]. The repair checks the owner, takes the lock and changes
/// the mode only through the locked descriptor. It only takes bits away, so it needs no proof of
/// a wallet. A folder without an owner bit keeps its mode, and the repair returns
/// [`StorageError::PermissionsChanged`] again. Only the user restores owner bits, with `chmod 700`.
pub fn repair_wallet_permissions(dir: &Path) -> Result<(), StorageError> {
    HardenedRoot::open_for_repair(dir.to_path_buf())?.set_private_mode()
}

/// Opens an existing wallet at `dir` using its live keychain unlock secret.
pub fn open_with_keychain(
    dir: &Path,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    let (mut root, mut states, keyring) = start_existing_wallet(dir)?;
    let staging = staging_account_for_dir(root.path())?;
    let store = open_via_keychain(
        &mut root,
        &mut states,
        &keyring,
        &staging,
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &staging, keychain)
}

/// Opens an existing wallet at `dir` using a user-supplied password.
pub fn open_with_password(
    dir: &Path,
    password: &Password,
    keychain: &mut dyn KeychainBackend,
    missing_floor: MissingFloor,
) -> Result<OpenedWallet, StorageError> {
    password.validate()?;
    let (mut root, mut states, keyring) = start_existing_wallet(dir)?;
    let staging = staging_account_for_dir(root.path())?;
    let (store, _) = open_matching_password_slot(
        &mut root,
        &mut states,
        &keyring,
        password,
        keychain,
        missing_floor,
    )?;
    finish_open(root, states, store, &staging, keychain)
}

/// Desktop creation has its own record. The shared startup cleanup would mistake a partial
/// restore for an interrupted create and erase the only surviving state.
fn read_for_open(root: &mut HardenedRoot) -> Result<Keyring, StorageError> {
    let io = |e: ofw_keyslot::IoError| StorageError::Io(e.op(), e.kind());
    if let Some(bytes) = root.read_keyring().map_err(io)? {
        return Keyring::parse(&bytes, Platform::Desktop)
            .map_err(|e| StorageError::KeyslotStart(StartError::Format(e)));
    }
    let names = root.states().map_err(io)?;
    if names
        .iter()
        .any(|name| crate::layout::is_hex_state_dir(name))
    {
        return Err(StorageError::NeedsRecovery);
    }
    let stat = |e: std::io::Error| StorageError::Io("stat_keyring_temp", e.kind());
    crate::fault::point("lstat").map_err(stat)?;
    match std::fs::symlink_metadata(root.path().join(crate::layout::KEYRING_TEMP_FILE)) {
        Ok(_) => Err(StorageError::NeedsRecovery),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(StorageError::NotFound),
        Err(e) => Err(stat(e)),
    }
}

fn start_existing_wallet(
    dir: &Path,
) -> Result<(HardenedRoot, WalletStates, Keyring), StorageError> {
    let mut root = HardenedRoot::open_existing(dir.to_path_buf())?;
    if erase_pending(&root)? {
        return Err(StorageError::ErasePending);
    }
    let keyring = read_for_open(&mut root)?;
    root.preserve_generations = true;
    let states = WalletStates::new(
        root.path().to_path_buf(),
        root.dir_fd(),
        root.dev_ino(),
        RekeyClock::at_rekey(0, 0),
    );
    Ok((root, states, keyring))
}

fn finish_open(
    mut root: HardenedRoot,
    mut states: WalletStates,
    mut store: Store,
    staging: &str,
    keychain: &mut dyn KeychainBackend,
) -> Result<OpenedWallet, StorageError> {
    let state_key = with_desktop_env(&mut root, &mut states, keychain, |env| store.state_key(env))
        .map_err(|_| StorageError::Locked)?;
    let adopt_res = states.adopt_state(store.state_gen(), &state_key);
    drop(state_key);
    adopt_res?;
    root.preserve_generations = false;
    root.delete_temp()
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?;
    root.apply_time_machine_exclusion();
    root.sync_root()
        .map_err(|e| StorageError::Io(e.op(), e.kind()))?;
    let issue = sweep_orphan_unlock_items(store.store_id(), &store.slot_ids(), staging, keychain);
    let mut wallet = OpenedWallet::from_parts(root, states, store);
    wallet.keychain_issue = issue;
    Ok(wallet)
}
