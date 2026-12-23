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
    let call = &calls[index];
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

/// Checks that a run stopped at its failed required sync `at`. Only the removal of a temporary
/// file may follow, so even a crash run shows a sync whose error the code ignored.
pub(crate) fn assert_stopped(calls: &[Call], at: usize, trace: &str) {
    let later: Vec<&str> = calls[at + 1..].iter().map(|call| call.op).collect();
    let stopped = calls[at + 1..]
        .iter()
        .all(|call| call.op == "unlink" && call.temp);
    assert!(stopped, "{trace}: calls after the failed sync: {later:?}");
}

#[cfg(test)]
mod tests {
    use crate::fault::plan::Call;
    use crate::tests_crash_syncs::declare_wipe_syncs;

    fn call(op: &'static str, recorded: bool, committed: bool, temp: bool) -> Call {
        Call {
            synced: None,
            changed: None,
            op,
            recorded,
            committed,
            temp,
        }
    }

    #[test]
    #[should_panic(expected = "wallet dir before record unlink")]
    fn omitting_the_final_directory_sync_fails_wipe_declaration() {
        let calls = vec![
            call("readdir.erase", true, false, false),
            call("fstatat", true, false, false),
            call("unlink", true, false, true),
            call("unlink", true, false, false),
            call("sync", false, false, false),
        ];
        let _ = declare_wipe_syncs(&calls, 0, 3, "missing final sync");
    }

    #[test]
    #[should_panic(expected = "keyring magic sync")]
    fn omitting_the_keyring_magic_sync_fails_wipe_declaration() {
        let calls = vec![
            call("readdir.erase", true, true, false),
            call("fstatat", true, true, false),
            call("wipe", true, true, false),
            call("wipe", true, true, false),
            call("sync", true, true, false),
            call("unlink", true, true, false),
            call("sync", true, false, false),
            call("unlink", true, false, false),
            call("sync", false, false, false),
        ];
        let _ = declare_wipe_syncs(&calls, 0, 7, "missing magic sync");
    }

    #[test]
    #[should_panic(expected = "keyring rest")]
    fn single_chunk_keyring_wipe_fails_wipe_declaration() {
        let calls = vec![
            call("readdir.erase", true, true, false),
            call("fstatat", true, true, false),
            call("wipe", true, true, false),
            call("sync", true, true, false),
            call("unlink", true, true, false),
            call("sync", true, false, false),
            call("unlink", true, false, false),
            call("sync", false, false, false),
        ];
        let _ = declare_wipe_syncs(&calls, 0, 6, "single-pass keyring wipe");
    }

    #[test]
    #[should_panic(expected = "resumed step 2 keyring")]
    fn omitting_the_parsed_keyring_sync_fails_erase_declaration() {
        let calls = vec![
            call("flock", true, true, false),
            call("read", true, true, false),
            call("sync", true, true, false),
            call("sync", true, true, false),
            call("read", true, true, false),
            call("readdir.erase", true, true, false),
        ];
        let _ = crate::tests_crash_syncs::declare_erase_syncs(&calls, true, "missing keyring sync");
    }
}
