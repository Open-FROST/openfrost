//! Standalone open, repair and live write have their own barriers outside create and erase.

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;

use crate::fault::plan::{Call, Mode};
use crate::layout::{KEYRING_FILE, KEYRING_TEMP_FILE};
use crate::tests_crash_support::{describe, every_target, planned, Case};
use crate::tests_crash_targets::{check, ACTIVE, STATE, TEMP, WALLET};
use crate::tests_create::private_file;
use crate::tests_lifecycle::T0;
use crate::{
    create_wallet, open_with_keychain, repair_wallet_permissions, CreateAuth, OpenedWallet,
    StorageError,
};

const PRIVATE: u32 = 0o700;
const PRIOR: &[u8] = b"prior";
const NEXT: &[u8] = b"next";

fn repair(case: &mut Case) -> Result<(), StorageError> {
    repair_wallet_permissions(&case.dir)
}

#[test]
fn every_call_of_a_permission_repair() {
    let mut case = Case::new("repair-trace", true);
    let (result, calls) = planned(None, &mut case, repair);
    result.unwrap();
    check(&calls, &[WALLET], "repair");
    every_target(&calls, 0, |target| {
        let mut case = Case::new("repair-run", true);
        let (result, calls) = planned(Some(target), &mut case, repair);
        let trace = describe("repair", target, &calls);
        assert!(result.is_err(), "{trace}");
        let (retry, retry_calls) = planned(None, &mut case, repair);
        retry.unwrap();
        check(&retry_calls, &[WALLET], &trace);
        assert_eq!(case.mode(), PRIVATE, "{trace}");
        calls
    });
}

fn populated() -> (Case, OpenedWallet) {
    let mut case = Case::new("session", false);
    let mut wallet = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0).unwrap();
    wallet.save_snapshot(PRIOR, T0 + 1).unwrap();
    (case, wallet)
}

fn reopen(case: &mut Case) -> Result<OpenedWallet, StorageError> {
    open_with_keychain(&case.dir, &mut case.kc, MissingFloor::Refuse)
}

fn open_at(target: Option<(usize, Mode)>) -> Vec<Call> {
    let (mut case, wallet) = populated();
    drop(wallet);
    private_file(&case.dir.join(KEYRING_TEMP_FILE), b"old keyring");
    private_file(&case.dir.join(TEMP), b"old state");
    let (result, calls) = planned(target, &mut case, reopen);
    check_open(&calls, result.is_ok());
    if result.is_ok() {
        assert!(!case.dir.join(KEYRING_TEMP_FILE).exists());
        assert!(!case.dir.join(TEMP).exists());
    }
    if let Some(target) = target {
        let trace = describe("open", target, &calls);
        if calls[target.0].op == "sync" {
            assert!(result.is_err(), "{trace}: ignored a failed barrier");
        }
        if let Ok(opened) = result {
            assert_eq!(opened.snapshot(), Some(PRIOR), "{trace}");
        }
    } else {
        drop(result.unwrap());
    }
    assert_eq!(reopen(&mut case).unwrap().snapshot(), Some(PRIOR));
    case.assert_unrelated_kept("open");
    calls
}

/// Step 5a covers both the temporary keyring removal and the exclusion attempt.
/// A fault can end the sequence early, but cannot reorder its operations.
fn check_open(calls: &[Call], completed: bool) {
    let expected = [
        "sync", "sync", "unlink", "sync", "sync", "unlink", "setxattr", "sync",
    ];
    let ops: Vec<_> = calls
        .iter()
        .map(|c| c.op)
        .filter(|op| expected.contains(op))
        .collect();
    assert!(expected.starts_with(&ops), "open step 5a: {ops:?}");
    if completed || ops.contains(&"setxattr") {
        assert_eq!(ops, expected, "open step 5a");
    }
    let targets = [KEYRING_FILE, WALLET, STATE, ACTIVE, WALLET];
    let attempted = ops.iter().filter(|&&op| op == "sync").count();
    check(calls, &targets[..attempted], "open");
}

#[test]
#[should_panic(expected = "open step 5a")]
fn an_early_root_barrier_cannot_cover_open_cleanup() {
    let mut calls = open_at(None);
    let unlink = calls.iter().rposition(|c| c.op == "unlink").unwrap();
    let last = calls.iter().rposition(|c| c.op == "sync").unwrap();
    let early = calls.remove(last);
    calls.insert(unlink, early);
    check_open(&calls, true);
}

#[test]
fn every_call_of_a_standalone_open() {
    let calls = open_at(None);
    every_target(&calls, 0, |target| open_at(Some(target)));
}

fn write_at(target: Option<(usize, Mode)>) -> Vec<Call> {
    let (mut case, mut wallet) = populated();
    let (result, calls) = planned(target, &mut case, |_| wallet.save_snapshot(NEXT, T0 + 2));
    let expected = if let Some(target) = target {
        let trace = describe("live write", target, &calls);
        let renamed = calls[..target.0].iter().any(|c| c.op == "rename");
        assert!(result.is_err(), "{trace}");
        assert_eq!(result == Err(StorageError::Poisoned), renamed, "{trace}");
        if renamed {
            NEXT
        } else {
            PRIOR
        }
    } else {
        result.unwrap();
        NEXT
    };
    assert_eq!(wallet.snapshot(), Some(expected));
    drop(wallet);
    assert_eq!(reopen(&mut case).unwrap().snapshot(), Some(expected));
    calls
}

#[test]
fn every_call_of_a_live_write() {
    let calls = write_at(None);
    check(&calls, &[TEMP, ACTIVE, ACTIVE], "live write");
    every_target(&calls, 0, |target| write_at(Some(target)));
}
