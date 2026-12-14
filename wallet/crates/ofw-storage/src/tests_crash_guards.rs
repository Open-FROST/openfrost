//! These functions guard the crash harness's records and compare a run with its numbered calls.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::MetadataExt;

use crate::fault::plan::Call;
use crate::tests_crash_fixtures::Erase;
use crate::tests_crash_support::Case;

/// Names the calls that a create or an erase may make only while its record exists. These calls
/// are every keychain call, wipe and `unlink`. The removal of a temporary file is exempt. So is
/// every `rmdir`, which removes only an empty directory.
pub(crate) fn record_guard(calls: &[Call], index: usize) -> bool {
    let call = calls[index];
    match call.op {
        "wipe" => true,
        "unlink" => !call.temp,
        op => op.starts_with("kc."),
    }
}

/// Checks that a committed keyring outlives a run without an erase record. Only a recorded
/// rollback or erase removes a keyring.
pub(crate) fn assert_commit_kept(case: &Case, calls: &[Call], trace: &str) {
    let committed = calls.iter().any(|call| call.committed);
    let recorded = calls.iter().any(|call| call.recorded);
    let kept = !committed || recorded || case.has_keyring();
    assert!(kept, "{trace}: lost the committed keyring");
}

/// Checks that a directory that the run had to keep is still the same directory, by device and
/// inode.
pub(crate) fn assert_same_dir(case: &Case, trace: &str) {
    let Some(origin) = case.origin else {
        return;
    };
    let meta = fs::symlink_metadata(&case.dir);
    let same = meta.is_ok_and(|meta| (meta.dev(), meta.ino()) == origin);
    assert!(
        same,
        "{trace}: replaced or removed a directory that it had to keep"
    );
}

/// Checks that a fresh erase's open wipes the obsolete state folder before the first keychain
/// deletion, inside the record.
pub(crate) fn assert_obsolete_state_wiped(start: Erase, calls: &[Call], trace: &str) {
    if !matches!(start, Erase::Fresh) {
        return;
    }
    let first = |op: &str| calls.iter().position(|call| call.op.starts_with(op));
    let wiped = matches!((first("wipe"), first("kc.delete")), (Some(w), Some(d)) if w < d);
    assert!(
        wiped,
        "{trace}: the open inside erase never wiped the obsolete state"
    );
}

/// Checks that the baseline's trace holds `count` calls named `op`, so that the sweep reaches
/// each branch that the protocol lists.
pub(crate) fn assert_ran(calls: &[Call], op: &str, count: usize, trace: &str) {
    let ran = calls.iter().filter(|call| call.op == op).count();
    assert_eq!(ran, count, "{trace}: {op} calls");
}
