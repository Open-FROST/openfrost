//! The required objects in order, including wipes derived from the starting fixture.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use crate::fault::plan::{Call, Mode};
use crate::layout::{ERASE_FILE, ERASE_TEMP_FILE, KEYRING_FILE, KEYRING_TEMP_FILE, STATE_FILE};
use crate::tests_crash_scenario::Create;
use crate::tests_crash_support::Case;
use crate::KeychainDomain;

pub(crate) const PARENT: &str = "..";
pub(crate) const WALLET: &str = ".";
pub(crate) const ACTIVE: &str = "state-0000000000000001";
pub(crate) const STATE: &str = "state-0000000000000001/state";
pub(crate) const TEMP: &str = "state-0000000000000001/state.tmp";
const OLD: &str = "state-00000000000000ab";
const OLD_STATE: &str = "state-00000000000000ab/state";
const RECORD: [&str; 3] = [ERASE_TEMP_FILE, WALLET, WALLET];
const COMMIT: [&str; 3] = [KEYRING_TEMP_FILE, WALLET, WALLET];

pub(crate) fn check(calls: &[Call], expected: &[&str], trace: &str) {
    let actual: Vec<_> = calls
        .iter()
        .filter(|c| c.op == "sync")
        .map(|c| {
            c.synced
                .as_deref()
                .and_then(|p| p.to_str())
                .unwrap_or("unknown")
        })
        .collect();
    assert_eq!(actual, expected, "{trace}: sync targets");
}

pub(crate) fn check_create(calls: &[Call], kind: Create, trace: &str) {
    let mut targets = vec![PARENT];
    targets.extend(RECORD);
    if kind != Create::FloorUnreadable {
        targets.extend([TEMP, ACTIVE, ACTIVE, WALLET]);
    }
    if kind == Create::PasswordMismatch {
        targets.extend([STATE, ACTIVE, WALLET]);
    } else if kind != Create::FloorUnreadable {
        targets.extend(COMMIT);
        targets.extend([STATE, ACTIVE]);
    }
    if kind == Create::Fallback {
        targets.extend(COMMIT);
    }
    if kind == Create::Rollback {
        targets.extend([STATE, ACTIVE, KEYRING_FILE, KEYRING_FILE]);
    }
    if !kind.succeeds() {
        targets.extend([WALLET, WALLET, PARENT]);
    } else {
        targets.push(WALLET);
    }
    check(calls, &targets, trace);
}

/// A resumed fixture can already have lost its obsolete state, live credential or keyring.
/// Inspect the fixture before the first numbered call, independent of the erase trace.
pub(crate) fn erase_targets(case: &Case) -> Vec<&'static str> {
    let mut targets = erase_prefix(case);
    let items = case.own_accounts(KeychainDomain::UnlockSecret);
    let proof = case.opens_with_keychain && items.iter().any(|a| a.starts_with("pwslot."));
    let old = case.dir.join(OLD).exists();
    if proof {
        targets.extend([KEYRING_FILE, WALLET]);
        if old {
            targets.extend([OLD_STATE, OLD, WALLET]);
        }
    }
    if case.dir.join(ACTIVE).exists() {
        targets.push(STATE);
        if case.dir.join(TEMP).exists() {
            targets.push(TEMP);
        }
        targets.push(ACTIVE);
    }
    if old && !proof {
        targets.extend([OLD_STATE, OLD]);
    }
    append_root_wipes(&mut targets, case);
    targets
}

fn erase_prefix(case: &Case) -> Vec<&'static str> {
    if !case.has_record() {
        return [KEYRING_FILE, ERASE_TEMP_FILE, WALLET, WALLET].into();
    }
    let mut targets = Vec::new();
    if case.has_keyring() {
        targets.push(KEYRING_FILE);
    }
    targets.extend([ERASE_FILE, WALLET]);
    targets
}

fn append_root_wipes(targets: &mut Vec<&'static str>, case: &Case) {
    if case.dir.join(KEYRING_TEMP_FILE).exists() {
        targets.push(KEYRING_TEMP_FILE);
    }
    if case.has_keyring() {
        targets.extend([KEYRING_FILE, KEYRING_FILE]);
    }
    if case.has_record() && case.dir.join(ERASE_TEMP_FILE).exists() {
        targets.push(ERASE_TEMP_FILE);
    }
    targets.extend([WALLET, WALLET]);
}

/// Faults can trigger new cleanup or leave different files for the wipe. Check every
/// attempted sync against the preceding operation, even past the end of the common prefix.
pub(crate) fn check_changes(calls: &[Call], fault: Option<(usize, Mode)>) {
    for (i, call) in calls.iter().enumerate().filter(|(_, c)| c.op == "sync") {
        let previous_failed =
            fault.is_some_and(|(at, mode)| at + 1 == i || (at < i && mode == Mode::Crash));
        // State cleanup still syncs the root after a failed removal. Open also
        // syncs the root when the exclusion attempt failed.
        let expected = if previous_failed {
            PathBuf::from(WALLET)
        } else {
            barrier_after(&calls[..i])
        };
        assert_eq!(
            call.synced.as_deref(),
            Some(expected.as_path()),
            "sync target at {i} after {} with {fault:?}",
            calls[i - 1].op
        );
    }
}

fn barrier_after(before: &[Call]) -> PathBuf {
    let last = before.last().expect("sync without an operation");
    if found_record_is_next(before) {
        return ERASE_FILE.into();
    }
    if let Some(dir) = adopt_dir(before) {
        return dir.join(STATE_FILE);
    }
    if last.op == "sync" {
        if let Some(dir) = adopt_dir(&before[..before.len() - 1]) {
            return dir.to_path_buf();
        }
    }
    match last.op {
        "flock" => PARENT.into(),
        "rmdir" if !last.recorded => PARENT.into(),
        "rmdir" => WALLET.into(),
        "write" | "wipe" | "unlink" => last.changed.clone().expect("unknown changed object"),
        "read" => KEYRING_FILE.into(),
        "sync" if before.iter().rev().nth(1).is_some_and(|c| c.op == "write") => {
            write_parent(before).into()
        }
        "rename" => write_parent(before).into(),
        "sync" | "fstatat" | "setxattr" | "fstat" => WALLET.into(),
        op => panic!("undeclared sync after {op}"),
    }
}

/// A resumed erase reads the record and then `keyring`. It syncs any `keyring` before the record.
fn found_record_is_next(before: &[Call]) -> bool {
    let ops: Vec<_> = before.iter().map(|c| c.op).collect();
    let entry: &[&str] = match before[0].committed {
        true => &["flock", "read", "read", "sync"],
        false => &["flock", "read", "read"],
    };
    before[0].recorded && ops == entry
}

/// `adopt_state` reads `state`, unlinks `state.tmp` in the state dir, syncs `state`, then syncs
/// that state dir.
fn adopt_dir(before: &[Call]) -> Option<&Path> {
    let [.., read, unlink] = before else {
        return None;
    };
    let dir = unlink.changed.as_deref()?;
    let state_dir = dir.to_str().is_some_and(crate::layout::is_hex_state_dir);
    (read.op == "read" && unlink.op == "unlink" && unlink.temp && state_dir).then_some(dir)
}

fn write_parent(before: &[Call]) -> &str {
    let written = before.iter().rev().find(|c| c.op == "write").unwrap();
    let file = written.changed.as_deref().expect("unknown write target");
    file.parent()
        .and_then(|p| p.to_str())
        .filter(|p| !p.is_empty())
        .unwrap_or(WALLET)
}
