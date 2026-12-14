//! The crash harness: it fails or crashes every disk and keychain call of create, create
//! rollback, erase and resumed erase in turn, runs the app's recovery path and checks the
//! invariants of `doc/modules/ofw-storage-protocol.md`.

#![forbid(unsafe_code)]

use std::fs::File;

use crate::fault::plan::Mode;
use crate::fs_unix::has_time_machine_exclusion_fd;
use crate::keychain::KeychainDomain;
use crate::tests_crash_support::{
    assert_no_wallet, describe, every_target, exists, faulted_op, planned, recover, Case,
    PRIOR_MODE,
};
use crate::tests_lifecycle::{pw, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;
use crate::StorageError;

/// Which create a scenario runs.
#[derive(Clone, Copy, Debug)]
enum Create {
    /// The keychain slot alone.
    Keychain,
    /// The keychain slot, then a fallback password whose two entries differ, so create rolls
    /// the new wallet back.
    Rollback,
}

fn create(case: &mut Case, kind: Create) -> Result<(), StorageError> {
    let (typed, retyped) = (pw("fallback-password-1"), pw("fallback-password-2"));
    let auth = match kind {
        Create::Keychain => CreateAuth::Keychain,
        Create::Rollback => CreateAuth::KeychainWithPasswordFallback {
            typed: &typed,
            retyped: &retyped,
        },
    };
    create_wallet(&case.dir, auth, &mut case.kc, T0).map(drop)
}

/// Checks a create that failed once and then ran its own undo on a healthy disk: the directory
/// is back as it was, and no keychain item of the new store stays.
fn assert_undone(case: &Case, faulted: Option<&str>, trace: &str) {
    let floors = case.accounts(KeychainDomain::VersionFloor);
    assert!(floors.is_empty(), "{trace}: a floor item stays: {floors:?}");
    if !case.existed {
        let kept = faulted == Some("rmdir");
        assert!(
            kept || !exists(&case.dir),
            "{trace}: create left its directory"
        );
        return;
    }
    if faulted != Some("fchmod") {
        assert_eq!(
            case.mode(),
            PRIOR_MODE,
            "{trace}: the directory keeps mode 0700"
        );
    }
    let dir = File::open(&case.dir).unwrap();
    let excluded = has_time_machine_exclusion_fd(&dir).unwrap();
    assert!(
        !excluded || faulted == Some("removexattr"),
        "{trace}: backups stay off"
    );
}

fn run_create(kind: Create, existed: bool, target: Option<(usize, Mode)>) -> Vec<&'static str> {
    let mut case = Case::new("crash-create", existed);
    let (result, calls) = planned(target, || create(&mut case, kind));
    let Some(target) = target else {
        return calls;
    };
    let trace = describe(
        &format!("{kind:?} create, existed {existed}"),
        target,
        &calls,
    );
    let failed_once = target.1 == Mode::FailOnce && result.is_err();
    if failed_once && matches!(probe_wallet(&case.dir, &case.kc.0), Ok(WalletProbe::Empty)) {
        assert_undone(&case, faulted_op(target, &calls), &trace);
    }
    recover(&mut case, &trace);
    assert_no_wallet(&case, &trace);
    calls
}

fn every_call_of_create(kind: Create, existed: bool) {
    let baseline = run_create(kind, existed, None);
    every_target(baseline.len(), |target| {
        run_create(kind, existed, Some(target));
    });
}

#[test]
fn every_call_of_a_keychain_create_in_a_new_directory() {
    every_call_of_create(Create::Keychain, false);
}

#[test]
fn every_call_of_a_keychain_create_in_an_existing_directory() {
    every_call_of_create(Create::Keychain, true);
}

#[test]
fn every_call_of_a_create_rollback_in_a_new_directory() {
    every_call_of_create(Create::Rollback, false);
}

#[test]
fn every_call_of_a_create_rollback_in_an_existing_directory() {
    every_call_of_create(Create::Rollback, true);
}

/// Where an erase run starts: a fresh erase, or a resumed erase that a crash at the numbered
/// call of a fresh erase left behind.
#[derive(Clone, Copy, Debug)]
enum Erase {
    Fresh,
    ResumedAt(usize),
}

/// Checks an erase's report: success leaves no record, and a failure leaves its record or a
/// whole wallet.
fn assert_reported(case: &Case, done: bool, trace: &str) {
    let (record, keyring) = (case.has_record(), case.has_keyring());
    assert!(!done || !record, "{trace}: reported done with its record");
    assert!(
        done || record || keyring,
        "{trace}: failed without its record"
    );
}

fn run_erase(start: Erase, target: Option<(usize, Mode)>) -> Vec<&'static str> {
    let mut case = Case::new("crash-erase", false);
    create(&mut case, Create::Keychain).unwrap();
    if let Erase::ResumedAt(at) = start {
        let (crashed, _) = planned(Some((at, Mode::Crash)), || {
            erase_wallet(&case.dir, &mut case.kc)
        });
        assert!(
            crashed.is_err() && case.has_record(),
            "resume point {at} has no record"
        );
    }
    let (result, calls) = planned(target, || erase_wallet(&case.dir, &mut case.kc));
    let Some(target) = target else {
        result.expect("erase without faults");
        return calls;
    };
    let trace = describe(&format!("{start:?} erase"), target, &calls);
    if target.1 == Mode::FailOnce {
        assert_reported(&case, result.is_ok(), &trace);
    }
    recover(&mut case, &trace);
    assert_no_wallet(&case, &trace);
    calls
}

fn every_call_of_erase(start: Erase) {
    let baseline = run_erase(start, None);
    every_target(baseline.len(), |target| {
        run_erase(start, Some(target));
    });
}

#[test]
fn every_call_of_an_erase() {
    let calls = run_erase(Erase::Fresh, None);
    let recorded = calls.iter().position(|op| *op == "rename");
    let keychain = calls.iter().position(|op| op.starts_with("kc."));
    assert!(
        recorded < keychain,
        "erase opens before its record: {calls:?}"
    );
    every_call_of_erase(Erase::Fresh);
}

#[test]
fn every_call_of_a_resumed_erase() {
    let fresh = run_erase(Erase::Fresh, None);
    let recorded = fresh
        .iter()
        .position(|op| *op == "rename")
        .expect("record rename")
        + 2;
    let deleted = fresh
        .iter()
        .rposition(|op| *op == "kc.delete")
        .expect("item delete")
        + 1;
    for at in [recorded, deleted] {
        every_call_of_erase(Erase::ResumedAt(at));
    }
}
