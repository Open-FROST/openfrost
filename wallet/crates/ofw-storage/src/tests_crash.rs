//! The crash harness for create. It fails or crashes every disk and keychain call of each create
//! in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.
//!
//! The default run sweeps one representative scenario per operation, each in one thread. The
//! command `cargo test -p ofw-storage -- --include-ignored every_call_of` runs every sweep.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use crate::fault::plan::{Call, Mode};
use crate::tests_crash_checks::{
    assert_clean, assert_created, assert_excluded_first, assert_record_guards, assert_undone,
};
use crate::tests_crash_guards::{
    assert_commit_kept, assert_ran, assert_same_dir, assert_stopped, record_guard,
};
use crate::tests_crash_recover::{expect_committed_floor, recover};
use crate::tests_crash_scenario::{create, Create, Dir, Scenario};
use crate::tests_crash_support::{describe, every_target, planned, Case, Fault};
use crate::tests_crash_syncs::declare_create_syncs;
use crate::StorageError;

/// Checks a create's outcome before any recovery runs. `fault` names the call that failed once,
/// which excuses the one change that the call makes. A create either finishes, or leaves its
/// record and reports `ErasePending`, or rolls back. Only a run without a fault or with one
/// non-fatal failure succeeds, and every success leaves a finished wallet. A keyring without the
/// record stays only after a failed sync of the record's removal, and that keyring holds the whole
/// wallet.
fn check_outcome(
    case: &Case,
    s: Scenario,
    result: &Result<(), StorageError>,
    fault: Fault,
    trace: &str,
) {
    let crashed = fault.op == "crash";
    match result {
        Ok(()) => assert_success(case, s, fault, trace),
        Err(err) if case.has_record() => {
            let pending = *err == StorageError::ErasePending;
            assert!(
                pending,
                "{trace}: a create that kept its record reported {err:?}"
            );
        }
        Err(err) if case.has_keyring() => {
            let unsynced = *err == StorageError::CreateNotDurable;
            assert!(
                unsynced,
                "{trace}: a failed create kept its keyring: {err:?}"
            );
            assert_created(case, s.kind.made(), fault.op, trace);
        }
        Err(_) if !crashed => assert_undone(case, fault, trace),
        _ => {}
    }
}

/// Names the calls whose one failure create survives. A failed exclusion becomes a backup
/// warning, and a failed staging cleanup becomes a cleanup issue.
const NON_FATAL: [&str; 3] = ["setxattr", "kc.delete.staging", "kc.has.staging"];

/// Checks that a create that reported success belongs to a succeeding scenario, survived at most
/// a non-fatal failure and left a whole wallet. No crash run succeeds, because a crash also fails
/// the required sync of create's last step.
fn assert_success(case: &Case, s: Scenario, fault: Fault, trace: &str) {
    let failing = !s.kind.succeeds();
    assert!(!failing, "{trace}: a failing create reported success");
    let survivable = fault.op == Fault::NONE.op || NON_FATAL.contains(&fault.op);
    assert!(survivable, "{trace}: create reported success");
    assert_created(case, s.kind.made(), fault.op, trace);
}

/// Runs a create without a fault, checks the run and returns its calls.
fn baseline(s: Scenario) -> Vec<Call> {
    let mut case = s.case();
    let (result, calls) = planned(None, &mut case, |case| create(case, s.kind));
    let name = format!("{s:?}");
    let succeeded = result.is_ok() == s.kind.succeeds();
    assert!(succeeded, "{name}: baseline {result:?}");
    assert_record_guards(&calls, record_guard, &name);
    assert_excluded_first(&calls, &name);
    assert_ran(&calls, "setxattr", 1, &name);
    assert_rollback_deletes_the_orphan(s.kind, &calls, &name);
    check_outcome(&case, s, &result, Fault::NONE, &name);
    calls
}

/// Runs a create whose call `target` fails. A failed sync in `required` interrupts the rollback,
/// so create keeps its record and reports `ErasePending`.
fn run_create(s: Scenario, target: (usize, Mode), required: &BTreeSet<usize>) -> Vec<Call> {
    let mut case = s.case();
    let (result, calls) = planned(Some(target), &mut case, |case| create(case, s.kind));
    let trace = describe(&format!("{s:?}"), target, &calls);
    assert_record_guards(&calls, record_guard, &trace);
    if required.contains(&target.0) {
        let pending = result == Err(StorageError::ErasePending) && case.has_record();
        assert!(
            pending,
            "{trace}: the rollback ignored its failed sync: {result:?}"
        );
        assert_stopped(&calls, target.0, &trace);
    }
    check_outcome(&case, s, &result, Fault::of(target, &calls), &trace);
    assert_commit_kept(&case, &calls, &trace);
    assert_same_dir(&case, &trace);
    expect_committed_floor(&mut case, &trace);
    recover(&mut case, s.kind.password().as_ref(), &trace);
    assert_clean(&case, &trace);
    calls
}

/// Checks that a rollback's baseline deletes the seeded orphan and the live item.
fn assert_rollback_deletes_the_orphan(kind: Create, calls: &[Call], name: &str) {
    let deletions = calls.iter().filter(|call| call.op == "kc.delete.pwslot");
    let expected = if kind == Create::Rollback { 2 } else { 0 };
    assert_eq!(deletions.count(), expected, "{name}: pwslot deletions");
}

/// Sweeps the calls of one scenario from the call that `first` picks in the baseline's trace.
/// Every protocol step's syncs are declared independently of the trace, and rollback syncs must
/// stop rollback with the record kept.
fn sweep_from(kind: Create, dir: Dir, first: impl Fn(&[Call]) -> usize) {
    let s = Scenario { kind, dir };
    let calls = baseline(s);
    let required = declare_create_syncs(&calls, kind, &format!("{s:?}"));
    every_target(&calls, first(&calls), |target| {
        run_create(s, target, &required)
    });
}

fn every_call_of(kind: Create, dir: Dir) {
    sweep_from(kind, dir, |_| 0);
}

/// Sweeps a rollback from its first keychain listing, which starts the erase of the new wallet.
/// The create sweeps cover the calls before.
#[test]
fn every_call_of_a_create_rollback_from_its_erase() {
    let first_listing = |calls: &[Call]| calls.iter().position(|c| c.op == "kc.list.unlock");
    sweep_from(Create::Rollback, Dir::New, |calls| {
        first_listing(calls).unwrap()
    });
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_keychain_create_in_a_new_directory() {
    every_call_of(Create::Keychain, Dir::New);
}

#[test]
fn every_call_of_a_keychain_create_in_a_found_directory() {
    every_call_of(Create::Keychain, Dir::Found);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_fallback_create() {
    every_call_of(Create::Fallback, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_create_rollback() {
    every_call_of(Create::Rollback, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_password_create() {
    every_call_of(Create::Password, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_failed_password_create() {
    every_call_of(Create::PasswordMismatch, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_failed_keychain_create() {
    every_call_of(Create::FloorUnreadable, Dir::New);
}

#[test]
#[should_panic(expected = "sync targets")]
fn a_wallet_sync_cannot_replace_the_adoption_sync() {
    let mut calls = baseline(Scenario {
        kind: Create::Keychain,
        dir: Dir::New,
    });
    let commit = calls.iter().rposition(|call| call.op == "rename").unwrap();
    let wallet = commit + 1;
    let adopt = calls
        .iter()
        .rposition(|call| call.op == "sync" && call.recorded)
        .unwrap();
    assert_ne!(wallet, adopt);
    calls[adopt] = calls[wallet].clone();
    declare_create_syncs(&calls, Create::Keychain, "wrong folder");
}

/// Check every declaration even when the long fault sweeps are disabled.
#[test]
fn every_create_baseline_syncs_the_expected_objects() {
    for kind in [
        Create::Keychain,
        Create::Password,
        Create::Fallback,
        Create::Rollback,
        Create::PasswordMismatch,
        Create::FloorUnreadable,
    ] {
        let calls = baseline(Scenario {
            kind,
            dir: Dir::New,
        });
        declare_create_syncs(&calls, kind, &format!("{kind:?}"));
    }
}
