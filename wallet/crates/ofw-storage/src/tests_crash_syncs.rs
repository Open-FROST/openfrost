//! Declares the required syncs per protocol step from the durability model and asserts that each
//! required sync runs in its exact position in the baseline trace.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::ops::Range;

use crate::fault::plan::Call;
use crate::tests_crash_scenario::Create;

/// Asserts that `calls[at]` is a `"sync"` and records `at` in `syncs`.
fn require_sync(calls: &[Call], at: usize, syncs: &mut BTreeSet<usize>, why: &str, trace: &str) {
    let op = calls.get(at).map(|c| c.op);
    assert_eq!(op, Some("sync"), "{trace}: missing sync ({why}) at {at}");
    syncs.insert(at);
}

/// Asserts the three durability syncs around an atomic file rename at `rename`: file sync before
/// rename, pre-rename directory sync, and post-rename directory sync.
fn declare_atomic_rename(
    calls: &[Call],
    rename: usize,
    syncs: &mut BTreeSet<usize>,
    label: &str,
    trace: &str,
) {
    assert!(rename >= 3, "{trace}: {label} rename too early at {rename}");
    assert_eq!(calls[rename].op, "rename", "{trace}: {label} rename");
    assert_eq!(calls[rename - 3].op, "write", "{trace}: {label} write");
    let pre_file = format!("{label} file");
    let pre_dir = format!("{label} pre-rename dir");
    let post_dir = format!("{label} post-rename dir");
    require_sync(calls, rename - 2, syncs, &pre_file, trace);
    require_sync(calls, rename - 1, syncs, &pre_dir, trace);
    require_sync(calls, rename + 1, syncs, &post_dir, trace);
}

/// Finds the record's `unlink` from `from` on: the non-temp `unlink` where `recorded` drops.
fn record_unlink(calls: &[Call], from: usize, trace: &str) -> usize {
    (from..calls.len() - 1)
        .find(|&i| {
            calls[i].op == "unlink" && !calls[i].temp && calls[i].recorded && !calls[i + 1].recorded
        })
        .unwrap_or_else(|| panic!("{trace}: missing record unlink"))
}

/// Declares and asserts every required sync inside a wipe (`readdir.erase` through the record's
/// `unlink`): each file wipe sync, the keyring's magic-first sync and rest sync, each state
/// directory's sync before `rmdir`, and the final wallet-directory sync before the record's unlink.
pub(crate) fn declare_wipe_syncs(
    calls: &[Call],
    wipe_start: usize,
    rec_unlink: usize,
    trace: &str,
) -> BTreeSet<usize> {
    assert_eq!(calls[wipe_start].op, "readdir.erase", "{trace}: wipe start");
    let mut required = BTreeSet::new();
    let final_why = "wallet dir before record unlink";
    require_sync(calls, rec_unlink - 1, &mut required, final_why, trace);
    for i in wipe_start..rec_unlink {
        if calls[i].op == "rmdir" {
            require_sync(calls, i - 1, &mut required, "state dir before rmdir", trace);
        }
        if calls[i].op == "wipe" && calls[i + 1].op != "wipe" {
            require_sync(calls, i + 1, &mut required, "wiped file bytes", trace);
        }
    }
    if calls[wipe_start].committed {
        declare_keyring_wipe_syncs(calls, wipe_start, rec_unlink, &mut required, trace);
    }
    let actual: BTreeSet<usize> = (wipe_start..rec_unlink)
        .filter(|&i| calls[i].op == "sync")
        .collect();
    assert_eq!(actual, required, "{trace}: wipe syncs mismatch");
    required
}

/// Asserts that a keyring wipe runs magic zeroing + magic sync before zeroing and syncing the rest.
fn declare_keyring_wipe_syncs(
    calls: &[Call],
    wipe_start: usize,
    rec_unlink: usize,
    required: &mut BTreeSet<usize>,
    trace: &str,
) {
    let kr_unlink = (wipe_start..rec_unlink)
        .find(|&i| calls[i].op == "unlink" && calls[i].committed && !calls[i + 1].committed)
        .unwrap_or_else(|| panic!("{trace}: missing keyring unlink"));
    let kr_start = calls[wipe_start..kr_unlink]
        .iter()
        .rposition(|c| c.op == "fstatat")
        .map(|off| wipe_start + off)
        .unwrap_or_else(|| panic!("{trace}: missing keyring fstatat"));
    assert_eq!(calls[kr_start + 1].op, "wipe", "{trace}: keyring magic");
    require_sync(calls, kr_start + 2, required, "keyring magic sync", trace);
    assert_eq!(calls[kr_start + 3].op, "wipe", "{trace}: keyring rest");
    require_sync(calls, kr_unlink - 1, required, "keyring rest sync", trace);
}

/// Asserts that every `"sync"` in `calls` belongs to either `required` or `allowed`.
fn assert_all_syncs_accounted(
    calls: &[Call],
    required: &BTreeSet<usize>,
    allowed: &BTreeSet<usize>,
    trace: &str,
) {
    let actual: BTreeSet<usize> = (0..calls.len())
        .filter(|&i| calls[i].op == "sync")
        .collect();
    let expected: BTreeSet<usize> = required.union(allowed).copied().collect();
    assert_eq!(actual, expected, "{trace}: unclassified or missing syncs");
}

/// Declares and asserts every sync of `create` per protocol step. Returns the required rollback
/// syncs (from `readdir.erase` to the record's unlink) whose failure must stop rollback with the
/// record kept.
pub(crate) fn declare_create_syncs(calls: &[Call], kind: Create, trace: &str) -> BTreeSet<usize> {
    crate::tests_crash_targets::check_create(calls, kind, trace);
    let mut create_syncs = BTreeSet::new();
    let flock = calls.iter().position(|c| c.op == "flock").unwrap();
    require_sync(calls, flock + 1, &mut create_syncs, "step 2 parent", trace);
    let rec_rename = (0..calls.len() - 1)
        .find(|&i| calls[i].op == "rename" && !calls[i].recorded && calls[i + 1].recorded)
        .unwrap_or_else(|| panic!("{trace}: missing record rename"));
    declare_atomic_rename(calls, rec_rename, &mut create_syncs, "step 6 record", trace);
    let state_end = declare_create_store_syncs(calls, kind, rec_rename, &mut create_syncs, trace);
    if kind.succeeds() {
        declare_create_finish_sync(calls, &mut create_syncs, trace);
        assert_all_syncs_accounted(calls, &create_syncs, &BTreeSet::new(), trace);
        return BTreeSet::new();
    }
    declare_create_rollback_syncs(calls, kind, state_end, &mut create_syncs, trace)
}

/// Declares the required syncs for steps 9, 10-12 and 16 when `kind` reaches them. Returns the
/// index immediately after step 9's final sync (or `rec_rename + 2` if step 9 did not run).
fn declare_create_store_syncs(
    calls: &[Call],
    kind: Create,
    rec_rename: usize,
    syncs: &mut BTreeSet<usize>,
    trace: &str,
) -> usize {
    if kind == Create::FloorUnreadable {
        return rec_rename + 2;
    }
    let state_mkdir = (rec_rename..calls.len())
        .find(|&i| calls[i].op == "mkdir")
        .unwrap_or_else(|| panic!("{trace}: missing step 9 state mkdir"));
    let state_rename = (state_mkdir..calls.len())
        .find(|&i| calls[i].op == "rename")
        .unwrap_or_else(|| panic!("{trace}: missing step 9 state rename"));
    declare_atomic_rename(calls, state_rename, syncs, "step 9 state", trace);
    require_sync(calls, state_rename + 2, syncs, "step 9 wallet dir", trace);
    if kind == Create::PasswordMismatch {
        return state_rename + 3;
    }
    declare_create_commit_syncs(calls, kind, syncs, trace);
    state_rename + 3
}

/// Declares the required syncs for steps 10-12 (`keyring` commit and state adoption) and step 16
/// (fallback `Store::add`).
fn declare_create_commit_syncs(
    calls: &[Call],
    kind: Create,
    syncs: &mut BTreeSet<usize>,
    trace: &str,
) {
    let kr_rename = (0..calls.len() - 1)
        .find(|&i| calls[i].op == "rename" && !calls[i].committed && calls[i + 1].committed)
        .unwrap_or_else(|| panic!("{trace}: missing step 11 keyring rename"));
    declare_atomic_rename(calls, kr_rename, syncs, "step 10-11 keyring", trace);
    assert_eq!(calls[kr_rename + 2].op, "read", "{trace}: step 12 adopt");
    assert_eq!(
        calls[kr_rename + 3].op,
        "unlink",
        "{trace}: step 12 temporary"
    );
    assert!(calls[kr_rename + 3].temp);
    require_sync(calls, kr_rename + 4, syncs, "step 12 state file", trace);
    require_sync(calls, kr_rename + 5, syncs, "step 12 state dir", trace);
    if kind == Create::Fallback {
        let add_rename = (kr_rename + 1..calls.len())
            .find(|&i| calls[i].op == "rename" && calls[i].committed && calls[i].recorded)
            .unwrap_or_else(|| panic!("{trace}: missing step 16 fallback rename"));
        declare_atomic_rename(calls, add_rename, syncs, "step 16 fallback", trace);
    }
}

/// Asserts step 17: record unlink followed by the required wallet-directory sync as the last call.
fn declare_create_finish_sync(calls: &[Call], syncs: &mut BTreeSet<usize>, trace: &str) {
    let n = calls.len();
    let unlink = &calls[n - 2];
    assert!(
        unlink.op == "unlink" && !unlink.temp && unlink.recorded,
        "{trace}: step 17 record unlink"
    );
    assert!(
        !calls[n - 1].recorded,
        "{trace}: record stayed after step 17"
    );
    require_sync(calls, n - 1, syncs, "step 17 record removal", trace);
}

/// Declares rollback syncs for a failing create scenario and returns the required wipe syncs.
fn declare_create_rollback_syncs(
    calls: &[Call],
    kind: Create,
    state_end: usize,
    create_syncs: &mut BTreeSet<usize>,
    trace: &str,
) -> BTreeSet<usize> {
    let wipe_start = calls
        .iter()
        .position(|c| c.op == "readdir.erase")
        .unwrap_or_else(|| panic!("{trace}: missing rollback readdir.erase"));
    let rec_unlink = record_unlink(calls, wipe_start, trace);
    let rollback = declare_wipe_syncs(calls, wipe_start, rec_unlink, trace);
    create_syncs.extend(&rollback);
    let mut allowed: BTreeSet<usize> = (rec_unlink + 1..calls.len())
        .filter(|&i| calls[i].op == "sync")
        .collect();
    if kind == Create::PasswordMismatch {
        allowed.extend((state_end..wipe_start).filter(|&i| calls[i].op == "sync"));
    }
    assert_all_syncs_accounted(calls, create_syncs, &allowed, trace);
    rollback
}

/// Declares and asserts every required sync of a fresh or resumed erase per protocol step.
pub(crate) fn declare_erase_syncs(
    calls: &[Call],
    parseable_keyring: bool,
    trace: &str,
) -> BTreeSet<usize> {
    let mut required = BTreeSet::new();
    declare_erase_entry_syncs(calls, parseable_keyring, &mut required, trace);
    let cleanup = declare_open_syncs_in_erase(calls, &mut required, trace);
    let wipe_start = calls
        .iter()
        .position(|c| c.op == "readdir.erase")
        .unwrap_or_else(|| panic!("{trace}: missing step 7 readdir.erase"));
    let rec_unlink = record_unlink(calls, wipe_start, trace);
    required.extend(declare_wipe_syncs(calls, wipe_start, rec_unlink, trace));
    let mut allowed: BTreeSet<usize> = cleanup.filter(|&i| calls[i].op == "sync").collect();
    assert_eq!(calls[rec_unlink + 1].op, "sync", "{trace}: step 8 sync");
    allowed.insert(rec_unlink + 1);
    assert_all_syncs_accounted(calls, &required, &allowed, trace);
    required
}

/// Declares step 1-3 syncs for fresh and resumed erase, including step 2's parsed-keyring sync.
fn declare_erase_entry_syncs(
    calls: &[Call],
    parseable_keyring: bool,
    required: &mut BTreeSet<usize>,
    trace: &str,
) {
    assert_eq!(calls[0].op, "flock", "{trace}: step 1 flock");
    assert_eq!(calls[1].op, "read", "{trace}: step 1 record read");
    if calls[0].recorded {
        require_sync(calls, 2, required, "resumed record file", trace);
        require_sync(calls, 3, required, "resumed record dir", trace);
        assert_eq!(calls[4].op, "read", "{trace}: step 2 keyring read");
        if parseable_keyring {
            require_sync(calls, 5, required, "resumed step 2 keyring", trace);
        }
        return;
    }
    assert_eq!(calls[2].op, "read", "{trace}: step 2 keyring read");
    require_sync(calls, 3, required, "fresh step 2 keyring", trace);
    let rec_rename = (0..calls.len() - 1)
        .find(|&i| calls[i].op == "rename" && !calls[i].recorded && calls[i + 1].recorded)
        .unwrap_or_else(|| panic!("{trace}: missing erase record rename"));
    declare_atomic_rename(calls, rec_rename, required, "step 3 record", trace);
}

/// Declares `Store::open`'s two required pre-cleanup syncs (`sync_keyring`, `sync_root`) when step
/// 4 opened a slot, and returns the housekeeping cleanup range between state listings.
fn declare_open_syncs_in_erase(
    calls: &[Call],
    required: &mut BTreeSet<usize>,
    trace: &str,
) -> Range<usize> {
    let listings: Vec<usize> = (0..calls.len())
        .filter(|&i| calls[i].op == "readdir.states")
        .collect();
    let Some(&first) = listings.first() else {
        return 0..0;
    };
    assert!(first >= 2, "{trace}: readdir.states too early");
    require_sync(calls, first - 2, required, "step 4 sync_keyring", trace);
    require_sync(calls, first - 1, required, "step 4 sync_root", trace);
    first..*listings.last().unwrap()
}
