//! The crash harness for erase. It fails or crashes every disk and keychain call of fresh and
//! resumed erases in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.
//!
//! The default run sweeps one representative scenario per operation, each in one thread. The
//! command `cargo test -p ofw-storage -- --include-ignored every_call_of` runs every sweep.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use crate::fault::plan::{Call, Mode};
use crate::keychain::KeychainDomain;
use crate::tests_crash_checks::{
    assert_clean, assert_erased, assert_kept, assert_record_guards, Before,
};
use crate::tests_crash_fixtures::{start_wallet, Erase};
use crate::tests_crash_guards::{
    assert_obsolete_state_wiped, assert_same_dir, assert_stopped, record_guard,
};
use crate::tests_crash_recover::recover;
use crate::tests_crash_support::{describe, every_target, planned, Case};
use crate::tests_crash_syncs::declare_erase_syncs;
use crate::wallet_erase::erase_wallet;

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

/// Runs an erase from `start` without a fault, checks the run and returns its calls and whether
/// the starting fixture held a parseable keyring.
fn baseline(start: Erase) -> (Vec<Call>, bool) {
    let mut case = start_case(start);
    let parseable = case.has_parseable_keyring();
    let targets = crate::tests_crash_targets::erase_targets(&case);
    let (result, calls) = planned(None, &mut case, erase);
    let name = format!("{start:?} erase");
    result.unwrap_or_else(|e| panic!("{name}: baseline {e:?}"));
    crate::tests_crash_targets::check(&calls, &targets, &name);
    assert_record_guards(&calls, record_guard, &name);
    assert_obsolete_state_wiped(start, &calls, &name);
    assert_lists_and_stats(start, &calls, &name);
    assert_temp_wipes(start, &calls, &name);
    assert_erased(&case, &name);
    (calls, parseable)
}

/// Runs an erase from `start` whose call `target` fails. A failed sync in `required` must stop
/// the erase, which then keeps its record.
fn run_erase(start: Erase, target: (usize, Mode), required: &BTreeSet<usize>) -> Vec<Call> {
    let mut case = start_case(start);
    let before = Before {
        items: case.own_accounts(KeychainDomain::UnlockSecret),
        files: case.files(),
    };
    let (result, calls) = planned(Some(target), &mut case, erase);
    let trace = describe(&format!("{start:?} erase"), target, &calls);
    assert_record_guards(&calls, record_guard, &trace);
    if required.contains(&target.0) {
        assert!(
            result.is_err(),
            "{trace}: the erase ignored its failed sync"
        );
        assert_stopped(&calls, target.0, &trace);
    }
    match result {
        Ok(()) => assert_erased(&case, &trace),
        Err(_) => assert_kept(&case, &before, &calls, &trace),
    }
    assert_same_dir(&case, &trace);
    recover(&mut case, None, &trace);
    assert_clean(&case, &trace);
    calls
}

/// Checks that a fresh erase numbers the listings and the `fstatat` reads that pick what the
/// erase deletes. The open's cleanup lists the state folders once, and the wipe lists the folder
/// once. Each wipe of a file or a state folder reads the entry's status first.
fn assert_lists_and_stats(start: Erase, calls: &[Call], trace: &str) {
    if !matches!(start, Erase::Fresh) {
        return;
    }
    for listing in ["readdir.states", "readdir.erase"] {
        assert!(
            calls.iter().any(|c| c.op == listing),
            "{trace}: no {listing}"
        );
    }
    let wipes = calls.iter().filter(|c| c.op == "fstatat").count();
    assert!(wipes >= 6, "{trace}: {wipes} fstatat calls");
}

/// Checks that the temp-file fixtures actually zero-wipe and sync all three temporary files
/// (`state.tmp`, `keyring.tmp` and `erase.tmp`) before unlinking them.
fn assert_temp_wipes(start: Erase, calls: &[Call], trace: &str) {
    if !matches!(
        start,
        Erase::InterruptedCreateTemps | Erase::ResumedWithTemps
    ) {
        return;
    }
    let wipe_start = calls.iter().position(|c| c.op == "readdir.erase").unwrap();
    let wiped_temps = (wipe_start + 2..calls.len())
        .filter(|&i| {
            calls[i].op == "unlink"
                && calls[i].temp
                && calls[i - 1].op == "sync"
                && calls[i - 2].op == "wipe"
        })
        .count();
    assert_eq!(wiped_temps, 3, "{trace}: wiped temporary files");
}

fn every_call_of(start: Erase) {
    let (calls, parseable) = baseline(start);
    let required = declare_erase_syncs(&calls, parseable, &format!("{start:?} erase"));
    every_target(&calls, 0, |target| run_erase(start, target, &required));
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
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_without_a_floor_item() {
    every_call_of(Erase::NoFloor);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_without_proof_of_ownership() {
    every_call_of(Erase::NotOwned);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_of_a_moved_unpromoted_wallet() {
    every_call_of(Erase::Moved);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_of_a_copy_below_the_floor() {
    every_call_of(Erase::BelowFloor);
}

/// Runs every call of an erase that resumes from the fresh erase's crash point `index`.
fn every_call_of_a_resumed_erase(index: usize) {
    let (fresh, _) = baseline(Erase::Fresh);
    every_call_of(Erase::ResumedAt(resume_points(&fresh)[index]));
}

#[test]
fn every_call_of_an_erase_resumed_after_its_record() {
    every_call_of_a_resumed_erase(0);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_its_last_deletion() {
    every_call_of_a_resumed_erase(1);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_the_keyring_wipe() {
    every_call_of_a_resumed_erase(2);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_resumed_after_the_keyring_unlink() {
    every_call_of_a_resumed_erase(3);
}

#[test]
fn every_call_of_an_erase_of_an_interrupted_create_with_temp_files() {
    every_call_of(Erase::InterruptedCreateTemps);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --include-ignored every_call_of"]
fn every_call_of_an_erase_resumed_with_temp_files() {
    every_call_of(Erase::ResumedWithTemps);
}

#[test]
fn every_erase_baseline_syncs_the_expected_objects() {
    let (fresh, _) = baseline(Erase::Fresh);
    let resumed = resume_points(&fresh).map(Erase::ResumedAt);
    let starts = [
        Erase::Fresh,
        Erase::NoFloor,
        Erase::NotOwned,
        Erase::Moved,
        Erase::BelowFloor,
        Erase::InterruptedCreateTemps,
        Erase::ResumedWithTemps,
    ];
    for start in starts.into_iter().chain(resumed) {
        let (calls, parseable) = baseline(start);
        declare_erase_syncs(&calls, parseable, &format!("{start:?}"));
    }
}
