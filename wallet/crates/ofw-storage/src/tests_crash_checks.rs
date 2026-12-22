//! These functions check the crash harness's invariants and run the app's recovery path.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ofw_keyslot::StoreId;

use crate::fault::plan::Call;
use crate::keychain::{floor_account, KeychainBackend, KeychainDomain};
use crate::tests_crash_guards::assert_same_dir;
use crate::tests_crash_support::{Case, Fault, PRIOR_MODE};
use crate::tests_lifecycle::T0;
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;

const FLOOR: KeychainDomain = KeychainDomain::VersionFloor;

/// Checks that every guarded call ran while the erase record existed, and that none ran after
/// the record went away. `guarded` names a call by its index in `calls`.
pub(crate) fn assert_record_guards(
    calls: &[Call],
    guarded: impl Fn(&[Call], usize) -> bool,
    trace: &str,
) {
    let (mut seen, mut removed) = (false, false);
    for (index, call) in calls.iter().enumerate() {
        seen |= call.recorded;
        removed |= seen && !call.recorded;
        let inside = (call.recorded && !removed) || !guarded(calls, index);
        assert!(
            inside,
            "{trace}: call {index} ({}) ran outside the record",
            call.op
        );
    }
}

/// Checks a finished erase: no record, no entry and no unlock item of the wallet. The floor item
/// stays with its value.
pub(crate) fn assert_erased(case: &Case, trace: &str) {
    assert_floor_kept(case, true, trace);
    assert!(!case.has_record(), "{trace}: reported done with its record");
    let left = case.entries();
    assert!(
        left.is_empty(),
        "{trace}: reported done with entries {left:?}"
    );
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    assert!(
        items.is_empty(),
        "{trace}: reported done with items {items:?}"
    );
}

/// Holds a wallet's unlock items and files before an erase run.
pub(crate) struct Before {
    pub(crate) items: Vec<String>,
    pub(crate) files: BTreeMap<PathBuf, Vec<u8>>,
}

/// Checks a failed erase: it left its record, or every file and unlock item that the wallet had
/// before. Once the record existed during the run, the record must stay.
pub(crate) fn assert_kept(case: &Case, before: &Before, calls: &[Call], trace: &str) {
    assert_floor_kept(case, false, trace);
    let published = calls.iter().any(|call| call.recorded);
    if published || case.has_record() {
        return assert!(case.has_record(), "{trace}: failed and lost its record");
    }
    let same = case.files() == before.files;
    assert!(
        same,
        "{trace}: changed the wallet's files without its record"
    );
    let before = &before.items;
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    let lost: Vec<_> = before.iter().filter(|acct| !items.contains(acct)).collect();
    assert!(
        lost.is_empty(),
        "{trace}: failed without its record and lost {lost:?}"
    );
}

/// Checks that a create excludes its folder from Time Machine before its record exists and before
/// its first keychain call.
pub(crate) fn assert_excluded_first(calls: &[Call], trace: &str) {
    let first = |hit: &dyn Fn(&Call) -> bool| calls.iter().position(hit);
    let excluded = first(&|call| call.op == "setxattr");
    let recorded = first(&|call| call.recorded);
    let keychain = first(&|call| call.op.starts_with("kc."));
    let before = |later: Option<usize>| matches!((excluded, later), (Some(x), Some(l)) if x < l);
    assert!(
        before(recorded),
        "{trace}: the record came before the exclusion"
    );
    assert!(
        before(keychain),
        "{trace}: a keychain call ran before the exclusion"
    );
}

/// Describes a successful create's wallet: its live `pwslot` items, its slots and the floor's
/// generation.
pub(crate) struct Created {
    pub(crate) items: usize,
    pub(crate) slots: usize,
    pub(crate) generation: u64,
}

/// Checks a create that reported success. The wallet is whole and holds the enrolled slots at the
/// expected generation. It also has the exact floor of its own store.
pub(crate) fn assert_created(case: &Case, made: Created, faulted: &str, trace: &str) {
    let whole = case.has_keyring() && !case.has_record();
    assert!(whole, "{trace}: created no wallet");
    let (store_id, generation, slot_count) = probe_created(case, trace);
    let shape = (slot_count, generation);
    assert_eq!(
        shape,
        (made.slots, made.generation),
        "{trace}: slots, generation"
    );
    assert_floor(case, &floor_account(store_id), generation, trace);
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    let staged = items.contains(&case.staging());
    assert!(
        !staged || faulted == "kc.delete.staging",
        "{trace}: staging stays"
    );
    let live = items
        .iter()
        .filter(|acct| acct.starts_with("pwslot."))
        .count();
    assert_eq!(live, made.items, "{trace}: items {items:?}");
}

/// Probes a created wallet, and returns its store, its generation and its slot count.
fn probe_created(case: &Case, trace: &str) -> (StoreId, u64, usize) {
    match probe_wallet(&case.dir, &case.kc) {
        Ok(WalletProbe::Locked {
            store_id,
            generation,
            slot_count,
            ..
        }) => (store_id, generation, slot_count),
        probed => panic!("{trace}: probe of the created wallet: {probed:?}"),
    }
}

/// Checks that the store's floor item `account` is the case's only floor item, and that the item
/// holds `generation`.
fn assert_floor(case: &Case, account: &str, generation: u64, trace: &str) {
    let floors = case.own_accounts(KeychainDomain::VersionFloor);
    assert_eq!(floors, [account], "{trace}: floor items {floors:?}");
    let floor = case.kc.inner.get(KeychainDomain::VersionFloor, account);
    let exact = (floor.unwrap()).is_some_and(|f| f.as_bytes() == generation.to_le_bytes());
    assert!(exact, "{trace}: the floor isn't generation {generation}");
}

/// Create gives a wallet directory this mode.
const PRIVATE_MODE: u32 = 0o700;

/// Checks a create failure without a record: no unlock item of the new store stays, and the
/// directory holds nothing. A found directory stays, `0700` once create tightened the directory
/// and excluded once create set the exclusion. A made directory goes, unless the failed call is
/// the lock, the `lstat` after `mkdir` or the directory's removal.
pub(crate) fn assert_undone(case: &Case, fault: Fault, trace: &str) {
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    assert!(items.is_empty(), "{trace}: unlock items stay: {items:?}");
    if !case.exists() {
        return assert!(!case.existed, "{trace}: removed a found directory");
    }
    let left = case.entries();
    assert!(left.is_empty(), "{trace}: entries stay: {left:?}");
    if case.existed {
        return assert_found_kept(case, fault, trace);
    }
    let kept = matches!(fault.op, "rmdir" | "flock" | "lstat");
    assert!(kept, "{trace}: create left its directory");
}

/// Checks the mode and the backup exclusion of a found directory after a failed create. The
/// exclusion exists only on macOS.
fn assert_found_kept(case: &Case, fault: Fault, trace: &str) {
    let mode = if fault.tightened {
        PRIVATE_MODE
    } else {
        PRIOR_MODE
    };
    assert_eq!(case.mode(), mode, "{trace}: the directory's mode");
    let excluded = cfg!(target_os = "macos") && fault.excluded;
    assert_eq!(case.excluded(), excluded, "{trace}: the backup exclusion");
}

/// Checks the state after recovery: the directory is empty, and no item of the wallet stays but
/// the floor item, with its value.
pub(crate) fn assert_clean(case: &Case, trace: &str) {
    assert_same_dir(case, trace);
    assert_floor_kept(case, true, trace);
    if case.exists() {
        let left = case.entries();
        assert!(
            left.is_empty(),
            "{trace}: entries stay after recovery: {left:?}"
        );
    }
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    assert!(
        items.is_empty(),
        "{trace}: unlock items outlive the wallet: {items:?}"
    );
    case.assert_unrelated_kept(trace);
}

/// Checks the store's floor item: the item keeps its value. Only a start without the item may
/// lack the item, and only before an open raised the floor.
fn assert_floor_kept(case: &Case, raised: bool, trace: &str) {
    let Some(floor) = &case.floor else {
        return;
    };
    let read = case
        .kc
        .inner
        .get(KeychainDomain::VersionFloor, &floor.account);
    match read.unwrap() {
        Some(value) => assert_eq!(value.as_bytes(), floor.value, "{trace}: the floor changed"),
        None => assert!(
            floor.missing_until_open && !raised,
            "{trace}: the floor item is gone"
        ),
    }
}

/// A created wallet's floor item must name the created keyring's store. A floor item of another
/// store fails the check, even with the right value.
#[test]
#[should_panic(expected = "floor items")]
fn a_floor_item_of_another_store_fails_the_created_check() {
    let mut case = Case::new("created-floor", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    let account = floor_account(created.unwrap().store_id());
    let value = case.kc.inner.get(FLOOR, &account).unwrap().unwrap();
    case.kc.inner.delete(FLOOR, &account).unwrap();
    let other = format!("{}{}", &account[..account.len() - 1], "x");
    case.kc.inner.set(FLOOR, &other, value.as_bytes()).unwrap();
    let made = Created {
        items: 1,
        slots: 1,
        generation: 1,
    };
    assert_created(&case, made, "none", "another store's floor");
}
