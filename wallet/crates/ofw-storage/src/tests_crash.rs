//! The crash harness for create. It fails or crashes every disk and keychain call of each create
//! in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.
//!
//! The default run sweeps one representative scenario per operation, each in one thread. The
//! command `cargo test -p ofw-storage -- --include-ignored every_call_of` runs every sweep.

#![forbid(unsafe_code)]

use ofw_keyslot::ChangeError;

use crate::fault::plan::{Call, Mode};
use crate::keychain::KeychainDomain;
use crate::tests_crash_checks::{
    assert_clean, assert_created, assert_excluded_before_sweep, assert_record_guards, assert_undone,
};
use crate::tests_crash_guards::{assert_commit_kept, assert_ran, assert_same_dir, create_guard};
use crate::tests_crash_recover::{expect_committed_floor, recover};
use crate::tests_crash_scenario::{create, Create, Dir, Scenario};
use crate::tests_crash_support::{describe, every_target, planned, record_write, Case, Fault};
use crate::StorageError;

/// Checks a create's outcome before any recovery runs. `fault` names the call that failed once,
/// which excuses the one change that the call makes.
fn check_outcome(
    case: &Case,
    s: Scenario,
    result: &Result<(), StorageError>,
    fault: Fault,
    trace: &str,
) {
    let crashed = fault.op == "crash";
    match result {
        Ok(()) if !crashed => assert_created(case, s.kind.made(), fault.op, trace),
        Err(err) if case.has_record() => {
            let pending = crashed || *err == StorageError::ErasePending;
            assert!(
                pending,
                "{trace}: a create that kept its record reported {err:?}"
            );
        }
        Err(err) if case.has_keyring() => assert_committed(case, s.kind, err, crashed, trace),
        Err(err) if !crashed && !may_have_committed(err) => assert_undone(case, fault, trace),
        _ => {}
    }
}

/// Checks a failed create that left its keyring. The wallet keeps an unlock item, and a failure
/// without a crash reports the wallet as created but incomplete.
fn assert_committed(case: &Case, kind: Create, err: &StorageError, crashed: bool, trace: &str) {
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    let unlockable = !kind.has_keychain_slot() || !items.is_empty();
    assert!(
        unlockable,
        "{trace}: a committed wallet lost every unlock item"
    );
    let reported = matches!(
        err,
        StorageError::CreatedIncomplete(_) | StorageError::KeyslotChange(ChangeError::Uncertain(_))
    );
    assert!(
        crashed || reported,
        "{trace}: a committed create reported {err:?}"
    );
}

/// Reports whether a failed create may have left a committed store, which undo must keep.
fn may_have_committed(err: &StorageError) -> bool {
    matches!(
        err,
        StorageError::CreatedIncomplete(_)
            | StorageError::KeyslotChange(
                ChangeError::Uncertain(_) | ChangeError::Damaged(_) | ChangeError::Cleanup(_)
            )
    )
}

fn run_create(s: Scenario, target: Option<(usize, Mode)>) -> Vec<Call> {
    let mut case = s.case();
    let (result, calls) = planned(target, &mut case, |case| create(case, s.kind));
    let name = format!("{s:?}");
    let Some(target) = target else {
        assert_eq!(
            result.is_ok(),
            s.kind.succeeds(),
            "{name}: baseline {result:?}"
        );
        assert_record_guards(&calls, create_guard, &name);
        assert_excluded_before_sweep(&calls, &name);
        let updates = usize::from(s.dir == Dir::Excluded && cfg!(target_os = "macos"));
        assert_ran(&calls, "setxattr", 1 + updates, &name);
        assert_rollback_deletes_the_orphan(s.kind, &calls, &name);
        check_outcome(&case, s, &result, Fault::NONE, &name);
        return calls;
    };
    let trace = describe(&name, target, &calls);
    assert_record_guards(&calls, create_guard, &trace);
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

pub(crate) fn every_call_of(kind: Create, dir: Dir) {
    sweep_from(kind, dir, |_| 0);
}

/// Sweeps the calls of one scenario from the call that `first` picks in the baseline's trace.
fn sweep_from(kind: Create, dir: Dir, first: impl Fn(&[Call]) -> usize) {
    let s = Scenario { kind, dir };
    let baseline = run_create(s, None);
    every_target(first(&baseline)..baseline.len(), |target| {
        run_create(s, Some(target));
    });
}

/// Sweeps a rollback from its record on. The create sweeps cover the calls before the record.
#[test]
fn every_call_of_a_create_rollback_from_its_record() {
    sweep_from(Create::Rollback, Dir::Found, record_write);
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
fn every_call_of_a_keychain_create_over_leftovers() {
    every_call_of(Create::Keychain, Dir::Leftovers);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_keychain_create_in_an_excluded_directory() {
    every_call_of(Create::Keychain, Dir::Excluded);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_fallback_create() {
    every_call_of(Create::Fallback, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_create_rollback_in_a_new_directory() {
    every_call_of(Create::Rollback, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_create_rollback_in_a_found_directory() {
    every_call_of(Create::Rollback, Dir::Found);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_password_create() {
    every_call_of(Create::Password, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_failed_password_create_in_a_new_directory() {
    every_call_of(Create::PasswordMismatch, Dir::New);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_failed_password_create_in_a_found_directory() {
    every_call_of(Create::PasswordMismatch, Dir::Found);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_a_failed_keychain_create_in_a_found_directory() {
    every_call_of(Create::FloorUnreadable, Dir::Found);
}
