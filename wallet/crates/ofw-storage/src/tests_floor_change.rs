//! Tests for a change that commits while another copy commits a newer generation. The change's
//! last floor check sees the newer floor, locks the stale session and reports a committed cleanup
//! failure.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use ofw_keyslot::{ChangeError, CleanupIssue, Keyring, Platform, SlotId};

use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::KEYRING_FILE;
use crate::tests_floor_race::FloorRace;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_session::OpenedWallet;
use crate::StorageError;

/// Returns the generation of the keyring at `keyring`, or `None` before the first commit.
fn generation_on_disk(keyring: &Path) -> Option<u64> {
    let bytes = fs::read(keyring).ok()?;
    Some(
        Keyring::parse(&bytes, Platform::Desktop)
            .ok()?
            .header()
            .generation,
    )
}

/// Raises the floor above the keyring's generation at the `nth` floor read after a commit, in
/// place of another copy that commits a newer generation. The first floor read with a keyring on
/// disk fixes the generation before the commit.
fn newer_copy_after_commit(
    keyring: PathBuf,
    nth: usize,
) -> impl FnMut(&mut MemoryKeychain, &str, usize) {
    let (mut first, mut after) = (None, 0);
    move |kc, account, _| {
        let Some(on_disk) = generation_on_disk(&keyring) else {
            return;
        };
        after += usize::from(on_disk > *first.get_or_insert(on_disk));
        if after == nth {
            let newer = (on_disk + 1).to_le_bytes();
            kc.set(KeychainDomain::VersionFloor, account, &newer)
                .unwrap();
        }
    }
}

/// The error of a change that committed and then found a newer floor.
fn stale() -> ChangeError {
    ChangeError::Cleanup(CleanupIssue::BelowFloor)
}

/// The first floor read after an addition's commit is the raise of the addition's step 7.
#[test]
fn a_password_added_while_another_copy_commits_locks_the_stale_session() {
    let dir = TestDir::new("floor-rises-add");
    let mut inner = MemoryKeychain::new();
    let mut wallet = create_wallet(&dir.wallet(), CreateAuth::Keychain, &mut inner, T0).unwrap();
    let committed = wallet.generation().unwrap() + 1;
    let newer = newer_copy_after_commit(dir.wallet().join(KEYRING_FILE), 1);
    let mut kc = FloorRace::new(inner, newer);
    let fallback = pw("fallback-password-1");
    let added = wallet.add_password_slot(Reauth::Keychain, &fallback, &fallback, &mut kc);
    assert_eq!(added.err(), Some(StorageError::KeyslotChange(stale())));
    assert!(wallet.is_locked());
    assert_eq!(wallet.generation(), Some(committed));
}

/// Makes a wallet with a keychain slot and a password slot. Returns the wallet, its keychain and
/// the password slot, the one slot without a keychain item.
fn fallback_wallet(dir: &TestDir) -> (OpenedWallet, MemoryKeychain, SlotId) {
    let one = pw("fallback-password-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &one,
    };
    let mut kc = MemoryKeychain::new();
    let wallet = create_wallet(&dir.wallet(), auth, &mut kc, T0).unwrap();
    let item = |slot| pwslot_account(wallet.store_id(), slot);
    let unlock = KeychainDomain::UnlockSecret;
    let slots = wallet.slot_ids().unwrap();
    let password = slots
        .into_iter()
        .find(|&slot| !kc.contains(unlock, &item(slot)).unwrap());
    (wallet, kc, password.unwrap())
}

/// A replacement's step 7 reads the floor before its deletions and again in its raise. The second
/// floor read after the commit is the raise's. The newer copy's item must outlive the stale
/// session.
#[test]
fn a_password_replaced_while_another_copy_commits_sweeps_no_item() {
    let dir = TestDir::new("floor-rises-replace");
    let (mut wallet, mut inner, password_slot) = fallback_wallet(&dir);
    let unlock = KeychainDomain::UnlockSecret;
    let newer_item = pwslot_account(wallet.store_id(), SlotId::new([0x42; 16]));
    inner.set(unlock, &newer_item, &[0x42; 32]).unwrap();
    let newer = newer_copy_after_commit(dir.wallet().join(KEYRING_FILE), 2);
    let mut kc = FloorRace::new(inner, newer);
    let two = pw("fallback-password-2");
    let replaced = wallet.replace_password_slot(
        Reauth::Keychain,
        password_slot,
        &two,
        &two,
        &mut kc,
        T0 + 10,
    );
    assert_eq!(replaced.err(), Some(StorageError::KeyslotChange(stale())));
    assert!(wallet.is_locked());
    assert!(kc.inner.borrow().contains(unlock, &newer_item).unwrap());
}

/// The new store never reached the caller, so create rolls the new wallet back.
#[test]
fn a_fallback_added_while_another_copy_commits_rolls_back() {
    let dir = TestDir::new("floor-rises-fallback");
    let newer = newer_copy_after_commit(dir.wallet().join(KEYRING_FILE), 1);
    let mut kc = FloorRace::new(MemoryKeychain::new(), newer);
    let one = pw("fallback-password-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &one,
        retyped: &one,
    };
    let created = create_wallet(&dir.wallet(), auth, &mut kc, T0);
    assert_eq!(created.err(), Some(StorageError::KeyslotChange(stale())));
    assert!(!dir.wallet().exists());
    let items = kc
        .inner
        .borrow()
        .list_accounts(KeychainDomain::UnlockSecret);
    assert!(items.unwrap().is_empty());
}
