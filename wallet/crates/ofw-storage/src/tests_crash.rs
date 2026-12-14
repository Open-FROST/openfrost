//! The crash harness for create. It fails or crashes every disk and keychain call of each create
//! in turn. Then it runs the app's recovery path and checks the invariants of
//! `doc/modules/ofw-storage-protocol.md`.
//!
//! The default run sweeps one representative scenario per operation, each in one thread. The
//! command `cargo test -p ofw-storage -- --ignored every_call_of` sweeps every scenario.

#![forbid(unsafe_code)]

use ofw_keyslot::{ChangeError, Password};

use crate::fault::plan::{Call, Mode};
use crate::keychain::KeychainDomain;
use crate::tests_crash_checks::{
    assert_clean, assert_excluded_before_sweep, assert_record_guards, assert_undone, recover,
};
use crate::tests_crash_support::{describe, every_target, planned, record_write, Case, Fault};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{pw, T0};
use crate::unlock::{CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::StorageError;

const FIRST_PASSWORD: &str = "fallback-password-1";
const SECOND_PASSWORD: &str = "fallback-password-2";

/// Names the create that a scenario runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Create {
    /// The create enrolls the keychain slot alone.
    Keychain,
    /// The create enrolls the keychain slot and then a fallback password.
    Fallback,
    /// The fallback password's two entries differ, so create rolls the new wallet back.
    Rollback,
    /// The create enrolls a password slot alone.
    Password,
    /// The password's two entries differ, so `Store::create` fails.
    PasswordMismatch,
    /// Every floor read fails, so `Store::create` fails before its commit.
    FloorUnreadable,
}

impl Create {
    fn succeeds(self) -> bool {
        matches!(self, Self::Keychain | Self::Fallback | Self::Password)
    }

    fn has_keychain_slot(self) -> bool {
        matches!(self, Self::Keychain | Self::Fallback)
    }

    /// Returns the password that a committed wallet of this scenario opens with.
    fn password(self) -> Option<Password> {
        matches!(self, Self::Fallback | Self::Password).then(|| pw(FIRST_PASSWORD))
    }
}

/// Describes one create scenario by its create, its directory's prior state and its leftovers.
#[derive(Clone, Copy, Debug)]
struct Scenario {
    kind: Create,
    existed: bool,
    leftovers: bool,
}

impl Scenario {
    fn case(self) -> Case {
        let case = Case::new("crash-create", self.existed);
        if self.leftovers {
            private_file(&case.dir.join("keyring.tmp"), b"half-written keyring");
            let state = private_dir(&case.dir.join("state-00000000000000AB"));
            private_file(&state.join("state"), &[0x5a; 3 * 8192]);
            private_file(&state.join("state.tmp"), b"staged leftover");
        }
        case
    }
}

fn create(case: &mut Case, kind: Create) -> Result<(), StorageError> {
    let (one, two) = (pw(FIRST_PASSWORD), pw(SECOND_PASSWORD));
    let auth = match kind {
        Create::Keychain | Create::FloorUnreadable => CreateAuth::Keychain,
        Create::Fallback => CreateAuth::KeychainWithPasswordFallback {
            typed: &one,
            retyped: &one,
        },
        Create::Rollback => CreateAuth::KeychainWithPasswordFallback {
            typed: &one,
            retyped: &two,
        },
        Create::Password => CreateAuth::Password {
            typed: &one,
            retyped: &one,
        },
        Create::PasswordMismatch => CreateAuth::Password {
            typed: &one,
            retyped: &two,
        },
    };
    case.kc.unreadable_floor = kind == Create::FloorUnreadable;
    let created = create_wallet(&case.dir, auth, &mut case.kc, T0).map(drop);
    case.kc.unreadable_floor = false;
    created
}

/// Checks a create that reported success: the wallet is whole and holds the enrolled slots.
fn assert_created(case: &Case, kind: Create, faulted: &str, trace: &str) {
    assert!(
        case.has_keyring() && !case.has_record(),
        "{trace}: created no wallet"
    );
    let floors = case.own_accounts(KeychainDomain::VersionFloor);
    assert_eq!(floors.len(), 1, "{trace}: floor items {floors:?}");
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
    let expected = usize::from(kind.has_keychain_slot());
    assert_eq!(live, expected, "{trace}: items {items:?}");
    let dirs = case.own_accounts(KeychainDomain::Directories);
    let registered = dirs.len() == 1 || faulted == "kc.set.dirs";
    assert!(registered, "{trace}: registrations {dirs:?}");
    if let Ok(WalletProbe::Locked { slot_count, .. }) = probe_wallet(&case.dir, &case.kc) {
        let slots = 1 + usize::from(kind == Create::Fallback);
        assert_eq!(slot_count, slots, "{trace}: slot count");
    }
}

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
        Ok(()) if !crashed => assert_created(case, s.kind, fault.op, trace),
        Err(_) if case.has_record() => {}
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
    // Store::create wipes its own files when it rolls back. Only the rollback's wipes, which
    // follow the record, need the record.
    let guarded = |op: &str, seen: bool| match op {
        "kc.delete.floor" | "kc.delete.pwslot" => true,
        "wipe" => seen,
        _ => false,
    };
    let Some(target) = target else {
        assert_eq!(
            result.is_ok(),
            s.kind.succeeds(),
            "{name}: baseline {result:?}"
        );
        assert_record_guards(&calls, guarded, &name);
        assert_excluded_before_sweep(&calls, &name);
        check_outcome(&case, s, &result, Fault::NONE, &name);
        return calls;
    };
    let trace = describe(&name, target, &calls);
    assert_record_guards(&calls, guarded, &trace);
    check_outcome(&case, s, &result, Fault::of(target, &calls), &trace);
    recover(&mut case, s.kind.password().as_ref(), &trace);
    assert_clean(&case, &trace);
    calls
}

fn every_call_of(kind: Create, existed: bool, leftovers: bool) {
    sweep_from(kind, existed, leftovers, |_| 0);
}

/// Sweeps the calls of one scenario from the call that `first` picks in the baseline's trace.
fn sweep_from(kind: Create, existed: bool, leftovers: bool, first: impl Fn(&[Call]) -> usize) {
    let s = Scenario {
        kind,
        existed,
        leftovers,
    };
    let baseline = run_create(s, None);
    every_target(first(&baseline)..baseline.len(), |target| {
        run_create(s, Some(target));
    });
}

/// Sweeps a rollback from its record on. The create sweeps cover the calls before the record.
#[test]
fn every_call_of_a_create_rollback_from_its_record() {
    sweep_from(Create::Rollback, true, false, record_write);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_keychain_create_in_a_new_directory() {
    every_call_of(Create::Keychain, false, false);
}

#[test]
fn every_call_of_a_keychain_create_in_a_found_directory() {
    every_call_of(Create::Keychain, true, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_keychain_create_over_leftovers() {
    every_call_of(Create::Keychain, true, true);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_fallback_create() {
    every_call_of(Create::Fallback, false, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_create_rollback_in_a_new_directory() {
    every_call_of(Create::Rollback, false, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_create_rollback_in_a_found_directory() {
    every_call_of(Create::Rollback, true, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_password_create() {
    every_call_of(Create::Password, false, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_failed_password_create_in_a_new_directory() {
    every_call_of(Create::PasswordMismatch, false, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_failed_password_create_in_a_found_directory() {
    every_call_of(Create::PasswordMismatch, true, false);
}

#[test]
#[ignore = "full crash sweep: cargo test -p ofw-storage -- --ignored every_call_of"]
fn every_call_of_a_failed_keychain_create_in_a_found_directory() {
    every_call_of(Create::FloorUnreadable, true, false);
}
