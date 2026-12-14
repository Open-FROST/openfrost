//! These functions check the crash harness's invariants and run the app's recovery path.

#![forbid(unsafe_code)]

use ofw_keyslot::{MissingFloor, Password};

use crate::fault::plan::Call;
use crate::keychain::{KeychainBackend, KeychainDomain};
use crate::layout::{is_hex_state_dir, KEYRING_TEMP_FILE};
use crate::tests_crash_guards::assert_same_dir;
use crate::tests_crash_support::{Case, Fault, PRIOR_MODE};
use crate::tests_lifecycle::T0;
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, open_with_password, probe_wallet};
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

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
        if guarded(calls, index) {
            let inside = call.recorded && !removed;
            assert!(
                inside,
                "{trace}: call {index} ({}) ran outside the record",
                call.op
            );
        }
    }
}

/// Checks a finished erase: no record, no entry and no unlock item of the wallet.
pub(crate) fn assert_erased(case: &Case, trace: &str) {
    assert!(!case.has_record(), "{trace}: reported done with its record");
    let left = case.entries();
    assert!(
        left.is_empty(),
        "{trace}: reported done with entries {left:?}"
    );
    let mut items = case.own_accounts(KeychainDomain::UnlockSecret);
    items.extend(case.own_accounts(KeychainDomain::Directories));
    assert!(
        items.is_empty(),
        "{trace}: reported done with items {items:?}"
    );
}

/// Checks a failed erase: it left its record, or a keyring with every unlock item that the
/// wallet had before. Once the record existed during the run, the record must stay.
pub(crate) fn assert_kept(case: &Case, before: &[String], calls: &[Call], trace: &str) {
    let published = calls.iter().any(|call| call.recorded);
    if published || case.has_record() {
        return assert!(case.has_record(), "{trace}: failed and lost its record");
    }
    assert!(
        case.has_keyring(),
        "{trace}: failed without its record or its keyring"
    );
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    let lost: Vec<_> = before.iter().filter(|acct| !items.contains(acct)).collect();
    assert!(
        lost.is_empty(),
        "{trace}: failed without its record and lost {lost:?}"
    );
}

/// Checks that create excludes the directory from backups before its sweep's first change, so
/// that leftovers which a failed sweep keeps stay out of backups.
pub(crate) fn assert_excluded_before_sweep(calls: &[Call], trace: &str) {
    let first = |op: &str| calls.iter().position(|call| call.op == op);
    let (excluded, swept) = (first("setxattr"), first("unlink"));
    let ordered = matches!((excluded, swept), (Some(x), Some(s)) if x < s);
    assert!(ordered, "{trace}: the sweep ran before the exclusion");
}

/// Describes a successful create's wallet: its live `pwslot` items, its slots and the floor's
/// generation.
pub(crate) struct Created {
    pub(crate) items: usize,
    pub(crate) slots: usize,
    pub(crate) generation: u64,
}

/// Checks a create that reported success: the wallet is whole, holds the enrolled slots, has the
/// exact floor and is registered.
pub(crate) fn assert_created(case: &Case, made: Created, faulted: &str, trace: &str) {
    let whole = case.has_keyring() && !case.has_record();
    assert!(whole, "{trace}: created no wallet");
    assert_floor(case, made.generation, trace);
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
    let dirs = case.own_accounts(KeychainDomain::Directories);
    let registered = dirs.len() == 1 || faulted == "kc.set.dirs";
    assert!(registered, "{trace}: registrations {dirs:?}");
    if let Ok(WalletProbe::Locked { slot_count, .. }) = probe_wallet(&case.dir, &case.kc) {
        assert_eq!(slot_count, made.slots, "{trace}: slot count");
    }
}

/// Checks that the store has exactly one floor item, and that the item holds `generation`.
fn assert_floor(case: &Case, generation: u64, trace: &str) {
    let floors = case.own_accounts(KeychainDomain::VersionFloor);
    assert_eq!(floors.len(), 1, "{trace}: floor items {floors:?}");
    let floor = case.kc.inner.get(KeychainDomain::VersionFloor, &floors[0]);
    let exact = (floor.unwrap()).is_some_and(|f| f.as_bytes() == generation.to_le_bytes());
    assert!(exact, "{trace}: the floor isn't generation {generation}");
}

/// Create gives a wallet directory this mode.
const PRIVATE_MODE: u32 = 0o700;

/// Checks a definite create failure: no item of the new store stays, and the directory is back
/// once it holds nothing. A failed call of an undo can leave creation leftovers, which the next
/// create sweeps. The leftovers keep a directory that create tightened private until then. A failed
/// call of the undo itself excuses the one change that the call makes.
pub(crate) fn assert_undone(case: &Case, fault: Fault, trace: &str) {
    let faulted = fault.op;
    assert_no_items(case, faulted, trace);
    let left = if case.exists() {
        case.entries()
    } else {
        Vec::new()
    };
    let leftovers = left
        .iter()
        .all(|name| name == KEYRING_TEMP_FILE || is_hex_state_dir(name));
    assert!(leftovers, "{trace}: entries stay: {left:?}");
    // A failed listing keeps the directory private, as leftovers do.
    if !left.is_empty() || faulted == "readdir" {
        return assert_leftovers_private(case, fault, trace);
    }
    if !case.existed {
        // A failed lock leaves the empty directory to the session that may hold the lock.
        let kept = case.exists();
        assert!(
            kept || faulted != "flock",
            "{trace}: removed an unlocked directory"
        );
        let removable = matches!(faulted, "rmdir" | "flock");
        return assert!(removable || !kept, "{trace}: create left its directory");
    }
    assert_restored(case, faulted, trace);
}

/// Checks that leftovers keep the private mode and the backup exclusion once create set the mode
/// and the exclusion. The exclusion exists only on macOS.
fn assert_leftovers_private(case: &Case, fault: Fault, trace: &str) {
    let private = !fault.tightened || case.mode() == PRIVATE_MODE;
    assert!(private, "{trace}: leftovers lost their private mode");
    let excluded = !cfg!(target_os = "macos") || !fault.excluded || case.excluded();
    assert!(excluded, "{trace}: leftovers lost their backup exclusion");
}

/// Checks that no floor item, unlock item or registration of the new store stays. A failed
/// deletion of the staging item excuses that item.
fn assert_no_items(case: &Case, faulted: &str, trace: &str) {
    let floors = case.own_accounts(KeychainDomain::VersionFloor);
    assert!(floors.is_empty(), "{trace}: a floor item stays: {floors:?}");
    let mut items = case.own_accounts(KeychainDomain::UnlockSecret);
    items.retain(|acct| faulted != "kc.delete.staging" || *acct != case.staging());
    items.extend(case.own_accounts(KeychainDomain::Directories));
    assert!(items.is_empty(), "{trace}: unlock items stay: {items:?}");
}

/// Checks that a found directory got back its prior mode and its prior backup exclusion.
fn assert_restored(case: &Case, faulted: &str, trace: &str) {
    let mode_kept = faulted == "fchmod" || case.mode() == PRIOR_MODE;
    assert!(
        mode_kept,
        "{trace}: the directory keeps mode {:o}",
        case.mode()
    );
    let exclusion_back = faulted == "removexattr" || case.excluded() == case.prior_exclusion;
    assert!(exclusion_back, "{trace}: the backup exclusion changed");
}

/// Brings the directory to a state without a wallet through public calls only. An empty or
/// restored directory gets a new wallet, which an erase then removes again.
pub(crate) fn recover(case: &mut Case, password: Option<&Password>, trace: &str) {
    if !case.exists() {
        let probed = probe_wallet(&case.dir, &case.kc);
        assert_eq!(
            probed,
            Ok(WalletProbe::Empty),
            "{trace}: probe of an absent folder"
        );
        return recreate(case, trace);
    }
    if case.mode() == PRIOR_MODE {
        return recreate(case, trace);
    }
    match probe_wallet(&case.dir, &case.kc) {
        Ok(WalletProbe::Empty) => recreate(case, trace),
        Ok(WalletProbe::ErasePending) => erase(case, "resumed erase", trace),
        Ok(WalletProbe::Locked {
            slot_count,
            has_keychain_unlock,
            ..
        }) => {
            if (has_keychain_unlock || password.is_some()) && !case.below_floor {
                open_committed(case, password, slot_count, trace);
            }
            erase(case, "erase", trace);
        }
        Err(err) => panic!("{trace}: probe: {err:?}"),
    }
}

fn recreate(case: &mut Case, trace: &str) {
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    drop(created.unwrap_or_else(|e| panic!("{trace}: the next create: {e:?}")));
    erase(case, "erase after the next create", trace);
}

fn erase(case: &mut Case, what: &str, trace: &str) {
    let erased = erase_wallet(&case.dir, &mut case.kc);
    erased.unwrap_or_else(|e| panic!("{trace}: {what}: {e:?}"));
}

type Opened = (Result<(), StorageError>, Option<Result<(), StorageError>>);

/// Opens a wallet with its keychain item and with `password`, under one floor rule.
fn open_both(case: &mut Case, password: Option<&Password>, missing: MissingFloor) -> Opened {
    let dir = case.dir.clone();
    let by_keychain = open_with_keychain(&dir, &mut case.kc, missing).map(drop);
    let by_password =
        password.map(|p| open_with_password(&dir, p, &mut case.kc, missing).map(drop));
    (by_keychain, by_password)
}

/// Opens a committed wallet with every credential that its slots hold. It refuses a missing
/// floor first, and confirms the floor only when the floor item is really gone.
fn open_committed(case: &mut Case, password: Option<&Password>, slots: usize, trace: &str) {
    let mut opened = open_both(case, password, MissingFloor::Refuse);
    let missing = Err(StorageError::MissingFloor);
    if opened.0 == missing || opened.1.as_ref() == Some(&missing) {
        let floors = case.own_accounts(KeychainDomain::VersionFloor);
        assert!(
            floors.is_empty(),
            "{trace}: refused the floor items {floors:?}"
        );
        opened = open_both(case, password, MissingFloor::Accept);
    }
    let (by_keychain, by_password) = opened;
    let opened = usize::from(by_keychain.is_ok())
        + usize::from(by_password.as_ref().is_some_and(Result::is_ok));
    let needed = if slots > 1 && password.is_some() {
        2
    } else {
        1
    };
    assert!(
        opened >= needed,
        "{trace}: committed wallet: keychain {by_keychain:?}, password {by_password:?}"
    );
}

/// Checks the state after recovery: the directory is empty, and no item of the wallet stays.
pub(crate) fn assert_clean(case: &Case, trace: &str) {
    assert_same_dir(case, trace);
    if case.exists() {
        let left = case.entries();
        assert!(
            left.is_empty(),
            "{trace}: entries stay after recovery: {left:?}"
        );
    }
    let mut items = case.own_accounts(KeychainDomain::UnlockSecret);
    items.extend(case.own_accounts(KeychainDomain::Directories));
    assert!(
        items.is_empty(),
        "{trace}: unlock items outlive the wallet: {items:?}"
    );
    case.assert_unrelated_kept(trace);
}
