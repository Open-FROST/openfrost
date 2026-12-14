//! This module holds the crash harness's scenario directories and the harness's runner.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use crate::fault::plan::{self, Call, Mode};
use crate::fs_unix::{exclude_from_time_machine_fd, has_time_machine_exclusion_fd};
use crate::keychain::{KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::layout::{ERASE_FILE, ERASE_TEMP_FILE, KEYRING_FILE};
use crate::tests_crash_fixtures::ExpectedFloor;
use crate::tests_lifecycle::TestDir;
use crate::tests_planned_keychain::PlannedKeychain;
use crate::unlock::staging_account_for_dir;

/// Sets the mode of a scenario directory that exists before create runs.
pub(crate) const PRIOR_MODE: u32 = 0o755;

/// Lists the accounts of other wallets that every run must leave alone.
const UNRELATED: [(KeychainDomain, &str); 4] = [
    (KeychainDomain::UnlockSecret, "pwslot.unrelated-store.1"),
    (KeychainDomain::UnlockSecret, "staging.unrelated-dir"),
    (KeychainDomain::VersionFloor, "floor.unrelated-store"),
    (
        KeychainDomain::Directories,
        "dirs.unrelated-store.unrelated-dir",
    ),
];

/// Holds one run's wallet directory, its keychain and whether the directory must outlive the run.
pub(crate) struct Case {
    _tmp: TestDir,
    pub(crate) dir: PathBuf,
    pub(crate) existed: bool,
    pub(crate) kc: PlannedKeychain,
    /// Lists the items of the wallet's store that every run must keep with their values. Nothing
    /// proves ownership of these items, or another folder still needs the items.
    pub(crate) kept: Vec<(KeychainDomain, String, Vec<u8>)>,
    /// Marks a keyring below its floor, which no recovery can open.
    pub(crate) below_floor: bool,
    /// Holds the device and inode of a directory that every run must keep.
    pub(crate) origin: Option<(u64, u64)>,
    /// Marks a directory that carried the backup exclusion before the run.
    pub(crate) prior_exclusion: bool,
    /// Marks a wallet that its keychain item must open once committed.
    pub(crate) opens_with_keychain: bool,
    /// Names the floor item that every erase must keep.
    pub(crate) floor: Option<ExpectedFloor>,
}

impl PlannedKeychain {
    /// Makes a keychain without faults that holds other wallets' items.
    fn with_unrelated_items() -> Self {
        let mut inner = MemoryKeychain::new();
        for (domain, account) in UNRELATED {
            inner.set(domain, account, &[0x77; 32]).unwrap();
        }
        Self {
            inner,
            unreadable_floor: false,
            seed_orphan: false,
        }
    }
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
        let mut case = Self {
            _tmp: tmp,
            dir,
            existed,
            kc: PlannedKeychain::with_unrelated_items(),
            kept: Vec::new(),
            below_floor: false,
            origin: None,
            prior_exclusion: false,
            opens_with_keychain: false,
            floor: None,
        };
        if existed {
            case.mark_found();
        }
        case
    }

    /// Marks the directory as one that every run must keep, by its device and inode.
    pub(crate) fn mark_found(&mut self) {
        let meta = fs::symlink_metadata(&self.dir).unwrap();
        self.existed = true;
        self.origin = Some((meta.dev(), meta.ino()));
    }

    /// Adds the existing item `(domain, account)` to the items that every run must keep.
    pub(crate) fn keep(&mut self, domain: KeychainDomain, account: &str) {
        let value = self.kc.inner.get(domain, account).unwrap().unwrap();
        let kept = (domain, account.to_owned(), value.as_bytes().to_vec());
        self.kept.push(kept);
    }

    /// Returns the accounts in `domain` without numbering a call.
    pub(crate) fn accounts(&self, domain: KeychainDomain) -> Vec<String> {
        self.kc.inner.list_accounts(domain).unwrap()
    }

    /// Returns the accounts in `domain` that belong to this case's wallet and may go.
    pub(crate) fn own_accounts(&self, domain: KeychainDomain) -> Vec<String> {
        let mut own = self.accounts(domain);
        own.retain(|acct| !UNRELATED.iter().any(|(_, other)| other == acct));
        own.retain(|acct| !self.kept.iter().any(|(_, kept, _)| kept == acct));
        own
    }

    /// Checks that every other wallet's item, and every kept item with its value, is still in the
    /// keychain.
    pub(crate) fn assert_unrelated_kept(&self, trace: &str) {
        for (domain, account) in UNRELATED {
            let kept = self.kc.inner.get(domain, account).unwrap().is_some();
            assert!(kept, "{trace}: deleted another wallet's {account}");
        }
        for (domain, account, value) in &self.kept {
            let item = self.kc.inner.get(*domain, account).unwrap();
            let kept = item.is_some_and(|item| item.as_bytes() == value.as_slice());
            assert!(kept, "{trace}: lost or changed the kept item {account}");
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

    /// Returns every file under the directory with its bytes. A crash in the record's write
    /// leaves a stale `erase.tmp`, which the map skips.
    pub(crate) fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        collect_files(&self.dir, &mut files);
        files.remove(&self.dir.join(ERASE_TEMP_FILE));
        files
    }

    /// Gives the found directory the Time Machine exclusion before the run.
    pub(crate) fn exclude(&mut self) {
        let dir = fs::File::open(&self.dir).unwrap();
        self.prior_exclusion = exclude_from_time_machine_fd(&dir).unwrap();
    }

    /// Reports whether the directory carries the Time Machine exclusion.
    pub(crate) fn excluded(&self) -> bool {
        has_time_machine_exclusion_fd(&fs::File::open(&self.dir).unwrap()).unwrap()
    }
}

/// Turns a live account into an orphaned account of the same store.
pub(crate) fn orphan_of(live: &str) -> String {
    let (head, last) = live.split_at(live.len() - 1);
    format!("{head}{}", if last == "0" { "1" } else { "0" })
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

/// Runs every target in `calls`, in both modes, and then fails once with every broken invariant,
/// one line per run. The runs share the caller's thread, so a sweep costs one core and leaves the
/// machine to other tests.
pub(crate) fn every_target(calls: Range<usize>, run: impl Fn((usize, Mode))) {
    let targets = calls.flat_map(|at| [(at, Mode::Crash), (at, Mode::FailOnce)]);
    let panics = targets.filter_map(|target| catch_unwind(AssertUnwindSafe(|| run(target))).err());
    let broken: Vec<String> = panics
        .map(|panic| match panic.downcast::<String>() {
            Ok(text) => *text,
            Err(other) => format!("{:?}", other.downcast_ref::<&str>()),
        })
        .collect();
    assert!(
        broken.is_empty(),
        "{} runs broke an invariant:\n{}",
        broken.len(),
        broken.join("\n")
    );
}

/// Returns the first call of the erase record's write, which starts with the `unlink` of a stale
/// `erase.tmp`.
pub(crate) fn record_write(calls: &[Call]) -> usize {
    let recorded = calls.iter().position(|call| call.recorded).unwrap();
    calls[..recorded]
        .iter()
        .rposition(|call| call.op == "unlink")
        .unwrap()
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

/// Names the call that a run failed once, and tells whether a `fchmod` and a `setxattr` ran
/// before that call.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fault {
    pub(crate) op: &'static str,
    pub(crate) tightened: bool,
    pub(crate) excluded: bool,
}

impl Fault {
    /// Marks a run without a fault.
    pub(crate) const NONE: Self = Self {
        op: "none",
        tightened: true,
        excluded: true,
    };

    /// Describes the fault of a run that targeted `target`. A crash names no single call.
    pub(crate) fn of(target: (usize, Mode), calls: &[Call]) -> Self {
        let (at, mode) = target;
        let ran = |op: &str| calls[..at].iter().any(|call| call.op == op);
        let op = match mode {
            Mode::FailOnce => calls[at].op,
            Mode::Crash => "crash",
        };
        let (tightened, excluded) = (ran("fchmod"), ran("setxattr"));
        Self {
            op,
            tightened,
            excluded,
        }
    }
}

/// Adds every file under `dir` to `files`.
fn collect_files(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match fs::symlink_metadata(&path).unwrap().is_dir() {
            true => collect_files(&path, files),
            false => drop(files.insert(path.clone(), fs::read(&path).unwrap())),
        }
    }
}
