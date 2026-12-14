//! The crash harness for erase. It fails or crashes every disk and keychain call of fresh and
//! resumed erases in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.

#![forbid(unsafe_code)]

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

/// Names the state that an erase run starts from.
#[derive(Clone, Copy, Debug)]
enum Erase {
    /// The run erases a keychain wallet whose store also has an orphaned item.
    Fresh,
    /// The wallet lost its floor item, so the open inside erase raises the floor again.
    NoFloor,
    /// The wallet lost its keychain item, so nothing proves ownership.
    NotOwned,
    /// The run resumes an erase that crashed at the numbered call.
    ResumedAt(usize),
}

/// Turns a live account into an orphaned account of the same store.
fn orphan_of(live: &str) -> String {
    let (head, last) = live.split_at(live.len() - 1);
    format!("{head}{}", if last == "0" { "1" } else { "0" })
}

/// Makes a keychain wallet with a large state, then changes its items as `start` asks.
fn wallet_case(start: Erase) -> Case {
    let mut case = Case::new("crash-erase", false);
    let created = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0);
    let mut wallet = created.unwrap();
    wallet
        .save_snapshot(&[0x5a; LARGE_SNAPSHOT], T0 + 1)
        .unwrap();
    let live = pwslot_account(wallet.store_id(), wallet.slot_ids().unwrap()[0]);
    let floor = floor_account(wallet.store_id());
    drop(wallet);
    case.existed = true;
    let kc = &mut case.kc.inner;
    match start {
        Erase::NoFloor => kc.delete(KeychainDomain::VersionFloor, &floor).unwrap(),
        Erase::NotOwned => kc.delete(KeychainDomain::UnlockSecret, &live).unwrap(),
        _ => {}
    }
    if !matches!(start, Erase::NotOwned) {
        let orphan = orphan_of(&live);
        kc.set(KeychainDomain::UnlockSecret, &orphan, &[0x66; 32])
            .unwrap();
    }
    case
}

fn erase(case: &mut Case) -> Result<(), crate::StorageError> {
    erase_wallet(&case.dir, &mut case.kc)
}

fn start_case(start: Erase) -> Case {
    let Erase::ResumedAt(at) = start else {
        return wallet_case(start);
    };
    let mut case = wallet_case(Erase::Fresh);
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
    every_target(baseline.len(), |target| {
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
fn every_call_of_an_erase_without_a_floor_item() {
    every_call_of(Erase::NoFloor);
}

#[test]
fn every_call_of_an_erase_without_proof_of_ownership() {
    every_call_of(Erase::NotOwned);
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
fn every_call_of_an_erase_resumed_after_its_last_deletion() {
    every_call_of_a_resumed_erase(1);
}

#[test]
fn every_call_of_an_erase_resumed_after_the_keyring_wipe() {
    every_call_of_a_resumed_erase(2);
}

#[test]
fn every_call_of_an_erase_resumed_after_the_keyring_unlink() {
    every_call_of_a_resumed_erase(3);
}
