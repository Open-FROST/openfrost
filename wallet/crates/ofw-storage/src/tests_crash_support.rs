//! The crash harness's keychain, scenario directories and runner.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use ofw_secret::Secret;

use crate::fault::plan::{self, Call, Mode};
use crate::fs_unix::has_time_machine_exclusion_fd;
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, KEYRING_FILE};
use crate::tests_lifecycle::TestDir;
use crate::unlock::staging_account_for_dir;
use crate::KeychainError;

/// Sets the mode of a scenario directory that exists before create runs.
pub(crate) const PRIOR_MODE: u32 = 0o755;

/// Caps the threads that share out one scenario's runs.
const MAX_THREADS: usize = 8;

/// Lists the accounts of other wallets that every run must leave alone.
const UNRELATED: [(KeychainDomain, &str); 3] = [
    (KeychainDomain::UnlockSecret, "pwslot.unrelated-store.1"),
    (KeychainDomain::UnlockSecret, "staging.unrelated-dir"),
    (KeychainDomain::VersionFloor, "floor.unrelated-store"),
];

/// Names each keychain call by its kind and by the kind of item that it touches.
const GETS: [&str; 4] = [
    "kc.get.floor",
    "kc.get.pwslot",
    "kc.get.staging",
    "kc.get.other",
];
const SETS: [&str; 4] = [
    "kc.set.floor",
    "kc.set.pwslot",
    "kc.set.staging",
    "kc.set.other",
];
const DELETES: [&str; 4] = [
    "kc.delete.floor",
    "kc.delete.pwslot",
    "kc.delete.staging",
    "kc.delete.other",
];
const LISTS: [&str; 4] = [
    "kc.list.floor",
    "kc.list.unlock",
    "kc.list.unlock",
    "kc.list.unlock",
];
const HAS: [&str; 4] = [
    "kc.has.floor",
    "kc.has.pwslot",
    "kc.has.staging",
    "kc.has.other",
];

/// Looks up the name of one keychain call.
fn call_name(call: usize, domain: KeychainDomain, account: &str) -> &'static str {
    let kind = match domain {
        KeychainDomain::VersionFloor => 0,
        _ if account.starts_with("pwslot.") => 1,
        _ if account.starts_with("staging.") => 2,
        _ => 3,
    };
    [GETS, SETS, DELETES, LISTS, HAS][call][kind]
}

/// Wraps a [`MemoryKeychain`] so that every call first passes the thread's fault plan.
pub(crate) struct PlannedKeychain {
    pub(crate) inner: MemoryKeychain,
    /// Fails every floor read, so that `Store::create` fails before its commit.
    pub(crate) unreadable_floor: bool,
}

fn keychain_point(call: usize, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
    crate::fault::point(call_name(call, domain, account)).map_err(|_| KeychainError::AuthFailed)
}

impl KeychainBackend for PlannedKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        keychain_point(0, domain, account)?;
        if self.unreadable_floor && domain == KeychainDomain::VersionFloor {
            return Err(KeychainError::AuthFailed);
        }
        self.inner.get(domain, account)
    }

    fn set(&mut self, domain: KeychainDomain, acct: &str, val: &[u8]) -> Result<(), KeychainError> {
        keychain_point(1, domain, acct)?;
        self.inner.set(domain, acct, val)
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        keychain_point(2, domain, account)?;
        self.inner.delete(domain, account)
    }

    fn contains(&self, domain: KeychainDomain, account: &str) -> Result<bool, KeychainError> {
        keychain_point(4, domain, account)?;
        self.inner.contains(domain, account)
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        keychain_point(3, domain, "")?;
        self.inner.list_accounts(domain)
    }
}

/// Holds one run's wallet directory, its keychain and whether the directory must outlive the run.
pub(crate) struct Case {
    _tmp: TestDir,
    pub(crate) dir: PathBuf,
    pub(crate) existed: bool,
    pub(crate) kc: PlannedKeychain,
}

impl Case {
    /// Makes a case whose wallet directory is absent, or empty with [`PRIOR_MODE`]. The keychain
    /// holds other wallets' items.
    pub(crate) fn new(label: &str, existed: bool) -> Self {
        let tmp = TestDir::new(label);
        let dir = tmp.wallet();
        if existed {
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(PRIOR_MODE)).unwrap();
        }
        let mut inner = MemoryKeychain::new();
        for (domain, account) in UNRELATED {
            inner.set(domain, account, &[0x77; 32]).unwrap();
        }
        let kc = PlannedKeychain {
            inner,
            unreadable_floor: false,
        };
        Self {
            _tmp: tmp,
            dir,
            existed,
            kc,
        }
    }

    /// Returns the accounts in `domain` without numbering a call.
    pub(crate) fn accounts(&self, domain: KeychainDomain) -> Vec<String> {
        self.kc.inner.list_accounts(domain).unwrap()
    }

    /// Returns the accounts in `domain` that belong to this case's wallet.
    pub(crate) fn own_accounts(&self, domain: KeychainDomain) -> Vec<String> {
        let mut own = self.accounts(domain);
        own.retain(|acct| !UNRELATED.iter().any(|(_, other)| other == acct));
        own
    }

    /// Checks that every other wallet's item is still in the keychain.
    pub(crate) fn assert_unrelated_kept(&self, trace: &str) {
        for (domain, account) in UNRELATED {
            let kept = self.kc.inner.get(domain, account).unwrap().is_some();
            assert!(kept, "{trace}: deleted another wallet's {account}");
        }
    }

    /// Returns this directory's staging account.
    pub(crate) fn staging(&self) -> String {
        staging_account_for_dir(&self.dir).unwrap()
    }

    pub(crate) fn has_record(&self) -> bool {
        fs::symlink_metadata(self.dir.join(ERASE_FILE)).is_ok()
    }

    pub(crate) fn has_keyring(&self) -> bool {
        fs::symlink_metadata(self.dir.join(KEYRING_FILE)).is_ok()
    }

    pub(crate) fn exists(&self) -> bool {
        fs::symlink_metadata(&self.dir).is_ok()
    }

    /// Returns the names in the directory.
    pub(crate) fn entries(&self) -> Vec<String> {
        let names = fs::read_dir(&self.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name());
        names
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }

    /// Returns the directory's permission bits.
    pub(crate) fn mode(&self) -> u32 {
        fs::metadata(&self.dir).unwrap().permissions().mode() & 0o777
    }

    /// Reports whether the directory carries the Time Machine exclusion.
    pub(crate) fn excluded(&self) -> bool {
        has_time_machine_exclusion_fd(&fs::File::open(&self.dir).unwrap()).unwrap()
    }
}

/// Runs `op` under a plan that fails or crashes at `target`, watching `case`'s erase record, and
/// returns the numbered calls.
pub(crate) fn planned<T>(
    target: Option<(usize, Mode)>,
    case: &mut Case,
    op: impl FnOnce(&mut Case) -> T,
) -> (T, Vec<Call>) {
    plan::arm_watching(target, Some(case.dir.clone()));
    let out = op(case);
    (out, plan::disarm_calls())
}

/// Runs every target for a trace of `len` calls, in both modes, and then fails once with every
/// broken invariant, one line per run. The runs share out over threads, and each thread has its
/// own fault plan.
pub(crate) fn every_target(len: usize, run: impl Fn((usize, Mode)) + Sync) {
    let targets: Vec<_> = (0..len)
        .flat_map(|at| [(at, Mode::Crash), (at, Mode::FailOnce)])
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = targets.len().div_ceil(threads.min(MAX_THREADS)).max(1);
    let broken: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (targets.chunks(chunk))
            .map(|part| scope.spawn(|| broken_runs(part, &run)))
            .collect();
        let joined = handles.into_iter().map(|handle| handle.join().unwrap());
        joined.flatten().collect()
    });
    assert!(
        broken.is_empty(),
        "{} runs broke an invariant:\n{}",
        broken.len(),
        broken.join("\n")
    );
}

/// Runs `targets` in turn and returns the message of each run that broke an invariant.
fn broken_runs(targets: &[(usize, Mode)], run: &impl Fn((usize, Mode))) -> Vec<String> {
    let panics = targets
        .iter()
        .filter_map(|&target| catch_unwind(AssertUnwindSafe(|| run(target))).err());
    panics
        .map(|panic| match panic.downcast::<String>() {
            Ok(text) => *text,
            Err(other) => format!("{:?}", other.downcast_ref::<&str>()),
        })
        .collect()
}

/// Describes one run for a failure message, and checks that the run reached its target.
pub(crate) fn describe(scenario: &str, target: (usize, Mode), calls: &[Call]) -> String {
    let (at, mode) = target;
    let op = calls.get(at).map_or("none", |call| call.op);
    let trace = format!("{scenario}: {mode:?} at call {at} ({op})");
    assert!(
        at < calls.len(),
        "{trace}: the run never reached its target"
    );
    trace
}

/// Names the call that a run failed once, and tells whether a `fchmod` ran before that call.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fault {
    pub(crate) op: &'static str,
    pub(crate) tightened: bool,
}

impl Fault {
    /// Marks a run without a fault.
    pub(crate) const NONE: Self = Self {
        op: "none",
        tightened: true,
    };

    /// Describes the fault of a run that targeted `target`. A crash names no single call.
    pub(crate) fn of(target: (usize, Mode), calls: &[Call]) -> Self {
        let (at, mode) = target;
        let tightened = calls[..at].iter().any(|call| call.op == "fchmod");
        let op = match mode {
            Mode::FailOnce => calls[at].op,
            Mode::Crash => "crash",
        };
        Self { op, tightened }
    }
}
