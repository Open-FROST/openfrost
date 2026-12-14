//! The crash harness for erase. It fails or crashes every disk and keychain call of fresh and
//! resumed erases in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.
//!
//! The default run sweeps one representative scenario per operation, each in one thread. The
//! command `cargo test -p ofw-storage -- --ignored every_call_of` sweeps every scenario.

#![forbid(unsafe_code)]

use ofw_keyslot::StoreId;

use crate::fault::plan::{Call, Mode};
use crate::keychain::{floor_account, pwslot_account, KeychainBackend, KeychainDomain};
use crate::tests_crash_checks::{
    assert_clean, assert_erased, assert_kept, assert_record_guards, recover,
};
use crate::tests_crash_support::{describe, every_target, planned, Case};
use crate::tests_lifecycle::T0;
use crate::unlock::CreateAuth;
use crate::wallet_create::create_wallet;
use crate::wallet_erase::erase_wallet;

/// Sizes a snapshot so that its sealed state file spans several wipe chunks.
const LARGE_SNAPSHOT: usize = 20 * 1024;

const UNLOCK: KeychainDomain = KeychainDomain::UnlockSecret;

/// Names the state that an erase run starts from. Every wallet starts registered, with an
/// orphaned item of its store.
#[derive(Clone, Copy, Debug)]
enum Erase {
    /// The run erases the wallet as made.
    Fresh,
    /// The wallet lost its floor item, so the open inside erase raises the floor again.
    NoFloor,
    /// The wallet lost its keychain item and its registration, so nothing proves ownership. The
    /// orphaned item stays.
    NotOwned,
    /// The wallet lost its keychain item, and its registration proves ownership.
    Registered,
    /// The registry lists another folder for the store, so the store's items stay.
    Shared,
    /// Create stopped before the registration and the promotion, and then the folder moved. A
    /// staging item of the old path opens the keyring.
    Moved,
    /// The floor passed the keyring's generation, and the registration is gone. The live item opens
    /// only an older copy, which proves nothing, so the items stay.
    BelowFloor,
    /// The run resumes an erase that crashed at the numbered call.
    ResumedAt(usize),
}

/// Turns a live account into an orphaned account of the same store.
fn orphan_of(live: &str) -> String {
    let (head, last) = live.split_at(live.len() - 1);
    format!("{head}{}", if last == "0" { "1" } else { "0" })
}

/// Makes a keychain wallet with a large state and an orphaned item. Returns the store and the
/// live item's account.
fn wallet_case() -> (Case, StoreId, String) {
    let mut case = Case::new("crash-erase", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    let mut wallet = created.unwrap();
    wallet
        .save_snapshot(&[0x5a; LARGE_SNAPSHOT], T0 + 1)
        .unwrap();
    let (store, slot) = (wallet.store_id(), wallet.slot_ids().unwrap()[0]);
    drop(wallet);
    case.existed = true;
    let live = pwslot_account(store, slot);
    case.kc
        .inner
        .set(UNLOCK, &orphan_of(&live), &[0x66; 32])
        .unwrap();
    (case, store, live)
}

/// Deletes the wallet's registration.
fn unregister(case: &mut Case) {
    for account in case.own_accounts(KeychainDomain::Directories) {
        case.kc
            .inner
            .delete(KeychainDomain::Directories, &account)
            .unwrap();
    }
}

/// Makes the wallet's state for `start`.
fn start_wallet(start: Erase) -> Case {
    let (mut case, store, live) = wallet_case();
    let (floor, orphan) = (floor_account(store), orphan_of(&live));
    match start {
        Erase::NoFloor => case
            .kc
            .inner
            .delete(KeychainDomain::VersionFloor, &floor)
            .unwrap(),
        Erase::NotOwned => {
            case.kc.inner.delete(UNLOCK, &live).unwrap();
            unregister(&mut case);
            case.keep(UNLOCK, &orphan);
        }
        Erase::Registered => case.kc.inner.delete(UNLOCK, &live).unwrap(),
        Erase::Shared => share(&mut case, store, &live, &orphan),
        Erase::Moved => move_unpromoted(&mut case, &live),
        Erase::BelowFloor => raise_floor_past(&mut case, &floor, [&live, &orphan]),
        Erase::Fresh | Erase::ResumedAt(_) => {}
    }
    case
}

/// Registers another folder for the store. The open in a recovery sweeps the orphaned item, so
/// the fixture drops the item.
fn share(case: &mut Case, store: StoreId, live: &str, orphan: &str) {
    let other = format!("dirs.{}.{}", store.to_hex(), "ab".repeat(32));
    let kc = &mut case.kc.inner;
    kc.delete(UNLOCK, orphan).unwrap();
    kc.set(KeychainDomain::Directories, &other, &[1]).unwrap();
    case.keep(UNLOCK, live);
    case.keep(KeychainDomain::VersionFloor, &floor_account(store));
    case.keep(KeychainDomain::Directories, &other);
}

/// Moves the live item's secret to another folder's staging item and drops the registration.
fn move_unpromoted(case: &mut Case, live: &str) {
    let staging = format!("staging.{}", "cd".repeat(32));
    let kc = &mut case.kc.inner;
    let secret = kc.get(UNLOCK, live).unwrap().unwrap();
    kc.set(UNLOCK, &staging, secret.as_bytes()).unwrap();
    kc.delete(UNLOCK, live).unwrap();
    unregister(case);
}

/// Raises the floor past the keyring's generation and drops the registration.
fn raise_floor_past(case: &mut Case, floor: &str, items: [&str; 2]) {
    let kc = &mut case.kc.inner;
    let read = kc
        .get(KeychainDomain::VersionFloor, floor)
        .unwrap()
        .unwrap();
    let generation = u64::from_le_bytes(read.as_bytes().try_into().unwrap());
    let raised = (generation + 1).to_le_bytes();
    kc.set(KeychainDomain::VersionFloor, floor, &raised)
        .unwrap();
    unregister(case);
    for item in items {
        case.keep(UNLOCK, item);
    }
    case.keep(KeychainDomain::VersionFloor, floor);
    case.below_floor = true;
}

fn erase(case: &mut Case) -> Result<(), crate::StorageError> {
    erase_wallet(&case.dir, &mut case.kc)
}

fn start_case(start: Erase) -> Case {
    let Erase::ResumedAt(at) = start else {
        return start_wallet(start);
    };
    let mut case = start_wallet(Erase::Fresh);
    let (crashed, _) = planned(Some((at, Mode::Crash)), &mut case, erase);
    assert!(
        crashed.is_err() && case.has_record(),
        "resume point {at} has no record"
    );
    case
}

fn run_erase(start: Erase, target: Option<(usize, Mode)>) -> Vec<Call> {
    let mut case = start_case(start);
    let before = case.own_accounts(KeychainDomain::UnlockSecret);
    let (result, calls) = planned(target, &mut case, erase);
    let guarded = |op: &str, _| op.starts_with("kc.") || op == "wipe";
    let name = format!("{start:?} erase");
    let Some(target) = target else {
        result.unwrap_or_else(|e| panic!("{name}: baseline {e:?}"));
        assert_record_guards(&calls, guarded, &name);
        assert_erased(&case, &name);
        return calls;
    };
    let trace = describe(&name, target, &calls);
    assert_record_guards(&calls, guarded, &trace);
    match (result, target.1) {
        (Ok(()), Mode::FailOnce) => assert_erased(&case, &trace),
        (Err(_), _) => assert_kept(&case, &before, &trace),
        (Ok(()), Mode::Crash) => {}
    }
    recover(&mut case, None, &trace);
    assert_clean(&case, &trace);
    calls
}

fn every_call_of(start: Erase) {
    let baseline = run_erase(start, None);
    every_target(0..baseline.len(), |target| {
        run_erase(start, Some(target));
    });
}

/// Returns the crash points after the record, after the last keychain deletion, after the
/// keyring's wipe and after the keyring's unlink.
fn resume_points(calls: &[Call]) -> [usize; 4] {
    let recorded = calls.iter().position(|call| call.recorded).unwrap();
    let deleted = calls
        .iter()
        .rposition(|call| call.op.starts_with("kc.delete"))
        .unwrap()
        + 1;
    let wiped = calls.iter().rposition(|call| call.op == "wipe").unwrap() + 1;
    assert_eq!(
        calls[wiped].op, "sync",
        "the keyring's wipe ends with a sync"
    );
    assert_eq!(
        calls[wiped + 1].op,
        "unlink",
        "the keyring's unlink follows its wipe"
    );
    [recorded, deleted, wiped, wiped + 2]
}

#[test]
fn every_call_of_an_erase() {
    every_call_of(Erase::Fresh);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_without_a_floor_item() {
    every_call_of(Erase::NoFloor);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_without_proof_of_ownership() {
    every_call_of(Erase::NotOwned);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_that_the_registry_proves() {
    every_call_of(Erase::Registered);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_of_one_of_two_registered_copies() {
    every_call_of(Erase::Shared);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_of_a_moved_unpromoted_wallet() {
    every_call_of(Erase::Moved);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_of_a_copy_below_the_floor() {
    every_call_of(Erase::BelowFloor);
}

/// Runs every call of an erase that resumes from the fresh erase's crash point `index`.
fn every_call_of_a_resumed_erase(index: usize) {
    let fresh = run_erase(Erase::Fresh, None);
    every_call_of(Erase::ResumedAt(resume_points(&fresh)[index]));
}

#[test]
fn every_call_of_an_erase_resumed_after_its_record() {
    every_call_of_a_resumed_erase(0);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_its_last_deletion() {
    every_call_of_a_resumed_erase(1);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_the_keyring_wipe() {
    every_call_of_a_resumed_erase(2);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_the_keyring_unlink() {
    every_call_of_a_resumed_erase(3);
}
