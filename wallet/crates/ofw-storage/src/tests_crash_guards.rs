//! These functions guard the crash harness's records and compare a run with its numbered calls.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::MetadataExt;

use crate::fault::plan::Call;
use crate::tests_crash_fixtures::Erase;
use crate::tests_crash_support::Case;

/// Reports whether a wipe ran before the call at `index`. Wallet files lose their content before
/// their names, so an earlier `unlink` only clears a temporary file.
fn after_wipe(calls: &[Call], index: usize) -> bool {
    calls[..index].iter().any(|call| call.op == "wipe")
}

/// Names the calls that an erase may make only while its record exists. These calls are every
/// keychain call, wipe and removal, and every `unlink` after the first wipe.
pub(crate) fn erase_guard(calls: &[Call], index: usize) -> bool {
    let op = calls[index].op;
    let unlinks_wallet = op == "unlink" && after_wipe(calls, index);
    op.starts_with("kc.") || matches!(op, "wipe" | "rmdir") || unlinks_wallet
}

/// Names the calls that a create may make only while its rollback's record exists. Deletions of
/// the store's items always need the record. Once a keyring was committed, every wipe, removal,
/// staging deletion and `unlink` after a wipe needs the record too. The promotion's staging
/// deletion and the removal of a made directory after the record are exempt.
pub(crate) fn create_guard(calls: &[Call], index: usize) -> bool {
    let op = calls[index].op;
    if matches!(
        op,
        "kc.delete.floor" | "kc.delete.pwslot" | "kc.delete.dirs"
    ) {
        return true;
    }
    if !calls[..=index].iter().any(|call| call.committed) {
        return false;
    }
    match op {
        "kc.delete.staging" => !promotes(calls, index),
        "wipe" => true,
        "unlink" => after_wipe(calls, index),
        "rmdir" => !restores(calls, index),
        _ => false,
    }
}

/// Reports whether the staging deletion at `index` finishes a promotion, which reads the promoted
/// item back first.
fn promotes(calls: &[Call], index: usize) -> bool {
    index > 0 && calls[index - 1].op == "kc.get.pwslot"
}

/// Reports whether the call at `index` follows the removal of the record, like the restore of a
/// made directory.
fn restores(calls: &[Call], index: usize) -> bool {
    let seen = calls[..index].iter().position(|call| call.recorded);
    seen.is_some_and(|at| calls[at..=index].iter().any(|call| !call.recorded))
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
