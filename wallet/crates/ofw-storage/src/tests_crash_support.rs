//! The crash harness's keychain, scenario directories, recovery path and invariant checks.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use ofw_keyslot::MissingFloor;
use ofw_secret::Secret;

use crate::fault::plan::{self, Mode};
use crate::fs_open::ensure_dir_empty;
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, KEYRING_FILE};
use crate::tests_lifecycle::TestDir;
use crate::unlock::{staging_account_for_dir, WalletProbe};
use crate::wallet_dir::{open_with_keychain, probe_wallet};
use crate::wallet_erase::erase_wallet;
use crate::KeychainError;

/// The mode that a scenario gives a directory that exists before create runs.
pub(crate) const PRIOR_MODE: u32 = 0o755;

/// The most threads that one scenario's runs share out over.
const MAX_THREADS: usize = 8;

/// A [`MemoryKeychain`] whose every call first passes the thread's fault plan.
pub(crate) struct PlannedKeychain(pub(crate) MemoryKeychain);

fn keychain_point(op: &'static str) -> Result<(), KeychainError> {
    crate::fault::point(op).map_err(|_| KeychainError::AuthFailed)
}

impl KeychainBackend for PlannedKeychain {
    fn get(&self, domain: KeychainDomain, account: &str) -> Result<Option<Secret>, KeychainError> {
        keychain_point("kc.get")?;
        self.0.get(domain, account)
    }

    fn set(&mut self, domain: KeychainDomain, acct: &str, val: &[u8]) -> Result<(), KeychainError> {
        keychain_point("kc.set")?;
        self.0.set(domain, acct, val)
    }

    fn delete(&mut self, domain: KeychainDomain, account: &str) -> Result<(), KeychainError> {
        keychain_point("kc.delete")?;
        self.0.delete(domain, account)
    }

    fn list_accounts(&self, domain: KeychainDomain) -> Result<Vec<String>, KeychainError> {
        keychain_point("kc.list")?;
        self.0.list_accounts(domain)
    }
}

/// One run's wallet directory, its keychain and whether the directory existed before create.
pub(crate) struct Case {
    _tmp: TestDir,
    pub(crate) dir: PathBuf,
    pub(crate) existed: bool,
    pub(crate) kc: PlannedKeychain,
}

impl Case {
    /// Makes a case whose wallet directory is absent, or empty with [`PRIOR_MODE`].
    pub(crate) fn new(label: &str, existed: bool) -> Self {
        let tmp = TestDir::new(label);
        let dir = tmp.wallet();
        if existed {
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(PRIOR_MODE)).unwrap();
        }
        let kc = PlannedKeychain(MemoryKeychain::new());
        Self {
            _tmp: tmp,
            dir,
            existed,
            kc,
        }
    }

    /// Returns the accounts in `domain` without numbering a call.
    pub(crate) fn accounts(&self, domain: KeychainDomain) -> Vec<String> {
        self.kc.0.list_accounts(domain).unwrap()
    }

    /// Returns this directory's staging account, which a crash before the first commit keeps.
    pub(crate) fn staging(&self) -> String {
        staging_account_for_dir(&self.dir).unwrap()
    }

    pub(crate) fn has_record(&self) -> bool {
        fs::symlink_metadata(self.dir.join(ERASE_FILE)).is_ok()
    }

    pub(crate) fn has_keyring(&self) -> bool {
        fs::symlink_metadata(self.dir.join(KEYRING_FILE)).is_ok()
    }

    /// Returns the directory's permission bits.
    pub(crate) fn mode(&self) -> u32 {
        fs::metadata(&self.dir).unwrap().permissions().mode() & 0o777
    }
}

/// Runs `op` under a plan that fails or crashes at `target`, and returns the numbered calls.
pub(crate) fn planned<T>(
    target: Option<(usize, Mode)>,
    op: impl FnOnce() -> T,
) -> (T, Vec<&'static str>) {
    plan::arm(target);
    let out = op();
    (out, plan::disarm())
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

/// Brings `dir` to a state without a wallet through public calls only, as the app would. A
/// directory that create found and never tightened, or gave its mode back, holds no wallet.
pub(crate) fn recover(case: &mut Case, trace: &str) {
    if case.existed && case.mode() == PRIOR_MODE {
        return;
    }
    let (dir, kc) = (&case.dir, &mut case.kc);
    match probe_wallet(dir, kc) {
        Ok(WalletProbe::Empty) => {}
        Ok(WalletProbe::ErasePending) => {
            erase_wallet(dir, kc).unwrap_or_else(|e| panic!("{trace}: resumed erase: {e:?}"));
        }
        Ok(WalletProbe::Locked { .. }) => {
            let opened = open_with_keychain(dir, kc, MissingFloor::Accept);
            drop(opened.unwrap_or_else(|e| panic!("{trace}: committed wallet: {e:?}")));
            erase_wallet(dir, kc).unwrap_or_else(|e| panic!("{trace}: erase: {e:?}"));
        }
        Err(err) => panic!("{trace}: probe: {err:?}"),
    }
}

/// Checks the state after recovery: no wallet, no unlock secret, and room for a new create.
pub(crate) fn assert_no_wallet(case: &Case, trace: &str) {
    if case.existed {
        assert!(
            case.dir.is_dir(),
            "{trace}: removed a directory that create found"
        );
    }
    if case.dir.exists() {
        assert!(
            !case.has_record() && !case.has_keyring(),
            "{trace}: wallet entries stay"
        );
        let canon = fs::canonicalize(&case.dir).unwrap();
        ensure_dir_empty(&canon).unwrap_or_else(|e| panic!("{trace}: create refuses: {e:?}"));
    }
    let staging = case.staging();
    let items = case.accounts(KeychainDomain::UnlockSecret);
    assert!(
        items.iter().all(|acct| *acct == staging),
        "{trace}: unlock items outlive the wallet: {items:?}"
    );
}

/// Describes one run for a failure message.
pub(crate) fn describe(scenario: &str, target: (usize, Mode), calls: &[&str]) -> String {
    let (at, mode) = target;
    let op = calls.get(at).copied().unwrap_or("none");
    format!("{scenario}: {mode:?} at call {at} ({op})")
}

/// Returns the operation name of the targeted call, when the run reached that call.
pub(crate) fn faulted_op(target: (usize, Mode), calls: &[&'static str]) -> Option<&'static str> {
    calls.get(target.0).copied()
}

/// Returns whether `path` exists, for a directory that a scenario expects gone.
pub(crate) fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
