//! Tests for the keyring wipe's magic-first sync and partial-persistence recovery.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use ofw_keyslot::KEYRING_MAGIC;

use crate::fault::plan::{self, Call, Mode};
use crate::keychain::MemoryKeychain;
use crate::layout::KEYRING_FILE;
use crate::tests_erase_recovery::assert_erased;
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{CreateAuth, Reauth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::probe_wallet;
use crate::wallet_erase::erase_wallet;

/// Storage sector size used to model partial persistence before `fsync`.
const SECTOR_BYTES: usize = 512;

/// Creates a three-slot wallet whose keyring spans multiple 512-byte sectors.
fn three_slot_wallet(wdir: &Path) -> (MemoryKeychain, Vec<u8>) {
    let mut kc = MemoryKeychain::new();
    let p1 = pw("correct-horse-wipe-slot-1");
    let p2 = pw("correct-horse-wipe-slot-2");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &p1,
        retyped: &p1,
    };
    let mut w = create_wallet(wdir, auth, &mut kc, T0).unwrap();
    w.add_password_slot(Reauth::Keychain, &p2, &p2, &mut kc)
        .unwrap();
    drop(w);
    let orig = fs::read(wdir.join(KEYRING_FILE)).unwrap();
    assert!(orig.len() > SECTOR_BYTES * 2, "keyring len {}", orig.len());
    (kc, orig)
}

/// Returns `(kr_start, kr_unlink, wipe_syncs)` for `keyring`'s wipe in `calls`.
fn keyring_wipe_span(calls: &[Call]) -> (usize, usize, Vec<usize>) {
    let kr_unlink = (0..calls.len() - 1)
        .find(|&i| calls[i].op == "unlink" && calls[i].committed && !calls[i + 1].committed)
        .expect("keyring unlink");
    let kr_start = calls[..kr_unlink]
        .iter()
        .rposition(|c| c.op == "fstatat")
        .expect("keyring fstatat");
    let syncs = (kr_start..kr_unlink)
        .filter(|&i| calls[i].op == "sync")
        .collect();
    (kr_start, kr_unlink, syncs)
}

/// Traces a fresh erase of a three-slot wallet and returns its calls.
fn trace_three_slot_erase(dir: &TestDir, name: &str) -> Vec<Call> {
    let wdir = dir.0.join(name);
    let (mut kc, _) = three_slot_wallet(&wdir);
    plan::arm_watching(None, Some(wdir.clone()));
    erase_wallet(&wdir, &mut kc).unwrap();
    plan::disarm_calls()
}

/// Runs `erase_wallet` crashing at `at`, writes `durable[..split] || current[split..]` to simulate
/// partial persistence where later bytes reached disk while earlier bytes did not, and verifies
/// that a resumed erase recovers cleanly.
fn recover_partial_wipe(
    wdir: &Path,
    kc: &mut MemoryKeychain,
    at: usize,
    durable: &[u8],
    split: usize,
) {
    plan::arm_watching(Some((at, Mode::Crash)), Some(wdir.to_path_buf()));
    let crashed = erase_wallet(wdir, kc);
    plan::disarm_calls();
    assert!(crashed.is_err());

    let kr = wdir.join(KEYRING_FILE);
    let current = fs::read(&kr).unwrap();
    assert_eq!(current.len(), durable.len());
    let mixed = mixed_keyring(durable, &current, split);
    fs::write(&kr, &mixed).unwrap();
    fs::set_permissions(&kr, fs::Permissions::from_mode(0o600)).unwrap();

    erase_wallet(wdir, kc).expect("resumed erase must recover after partial wipe persistence");
    assert_erased(wdir);
}

/// Before the first sync only magic bytes may differ. At the second sync every later byte
/// must already be zero in the cache. Restore a prefix from the last durable image.
fn mixed_keyring(durable: &[u8], current: &[u8], split: usize) -> Vec<u8> {
    let magic = KEYRING_MAGIC.len();
    assert_eq!(&current[..magic], &[0; KEYRING_MAGIC.len()]);
    let mut mixed = durable.to_vec();
    mixed[split..].copy_from_slice(&current[split..]);
    if durable.starts_with(&KEYRING_MAGIC) {
        assert_eq!(&current[magic..], &durable[magic..]);
        assert_eq!(mixed, durable);
    } else {
        assert_eq!(&durable[..magic], &[0; KEYRING_MAGIC.len()]);
        assert!(current[magic..].iter().all(|&b| b == 0));
        assert_eq!(&mixed[..split], &durable[..split]);
        assert!(mixed[split..].iter().all(|&b| b == 0));
    }
    mixed
}

/// Captures the durable keyring bytes right after the sync at `done_sync` by crashing at the next
/// call, then runs a resumed erase crashing at its last keyring wipe sync to test partial
/// persistence of the second wipe phase.
fn check_later_wipe_sync(dir: &TestDir, label: &str, done_sync: usize, split: usize) {
    let wdir = dir.0.join(label);
    let (mut kc, orig) = three_slot_wallet(&wdir);
    plan::arm_watching(Some((done_sync + 1, Mode::Crash)), Some(wdir.clone()));
    assert!(erase_wallet(&wdir, &mut kc).is_err());
    plan::disarm_calls();
    let durable = fs::read(wdir.join(KEYRING_FILE)).unwrap();

    let magic = KEYRING_MAGIC.len();
    assert_eq!(&durable[magic..], &orig[magic..]);
    let twin = dir.0.join(format!("{label}-twin"));
    let (mut twin_kc, _) = three_slot_wallet(&twin);
    plan::arm_watching(Some((done_sync + 1, Mode::Crash)), Some(twin.clone()));
    assert!(erase_wallet(&twin, &mut twin_kc).is_err());
    plan::disarm_calls();
    plan::arm_watching(None, Some(twin.clone()));
    erase_wallet(&twin, &mut twin_kc).unwrap();
    let resumed_calls = plan::disarm_calls();
    let (_, _, resumed_syncs) = keyring_wipe_span(&resumed_calls);
    let last_sync = *resumed_syncs.last().expect("resumed keyring wipe sync");
    recover_partial_wipe(&wdir, &mut kc, last_sync, &durable, split);
}

/// If power fails before a keyring wipe's sync and later sectors or chunks persist while the first
/// bytes revert to the last synced state, resumed erase must still finish cleanly.
#[test]
fn resumed_erase_recovers_if_a_later_chunk_persists_before_the_first() {
    let dir = TestDir::new("wipe-partial");
    let calls = trace_three_slot_erase(&dir, "trace");
    let (_, _, syncs) = keyring_wipe_span(&calls);
    assert!(!syncs.is_empty());

    for (tag, split) in [("sector", SECTOR_BYTES), ("magic", KEYRING_MAGIC.len())] {
        let wdir = dir.0.join(format!("first-{tag}"));
        let (mut kc, orig) = three_slot_wallet(&wdir);
        recover_partial_wipe(&wdir, &mut kc, syncs[0], &orig, split);
        if syncs.len() > 1 {
            check_later_wipe_sync(&dir, &format!("second-{tag}"), syncs[0], split);
        }
    }
}

/// Faults the keyring's magic sync in `mode` and checks that erase stops with the record kept and
/// every byte past the magic untouched.
fn assert_magic_sync_stops_wipe(wdir: &Path, sync_at: usize, mode: Mode) {
    let (mut kc, orig) = three_slot_wallet(wdir);
    plan::arm_watching(Some((sync_at, mode)), Some(wdir.to_path_buf()));
    let err = erase_wallet(wdir, &mut kc);
    plan::disarm_calls();
    assert!(err.is_err(), "{mode:?}: magic sync failure ignored");
    assert_eq!(probe_wallet(wdir, &kc), Ok(WalletProbe::ErasePending));
    let on_disk = fs::read(wdir.join(KEYRING_FILE)).unwrap();
    let magic = KEYRING_MAGIC.len();
    assert_eq!(&on_disk[..magic], &[0; KEYRING_MAGIC.len()]);
    assert_eq!(&on_disk[magic..], &orig[magic..]);
    erase_wallet(wdir, &mut kc).expect("resumed erase finishes");
    assert_erased(wdir);
}

/// The keyring wipe must zero and sync the magic before touching any remaining bytes, and failing
/// that sync must stop the erase with the record kept and the rest of the keyring untouched.
#[test]
fn keyring_wipe_syncs_its_zeroed_magic_before_wiping_the_rest() {
    let dir = TestDir::new("wipe-magic-sync");
    let calls = trace_three_slot_erase(&dir, "trace");
    let (kr_start, kr_unlink, syncs) = keyring_wipe_span(&calls);
    let ops: Vec<&str> = calls[kr_start + 1..kr_unlink]
        .iter()
        .map(|c| c.op)
        .collect();
    assert_eq!(syncs.len(), 2, "expected magic sync and rest sync: {ops:?}");
    assert_eq!(&ops[..3], ["wipe", "sync", "wipe"], "{ops:?}");
    assert_eq!(ops.last(), Some(&"sync"), "{ops:?}");
    for mode in [Mode::FailOnce, Mode::Crash] {
        assert_magic_sync_stops_wipe(&dir.0.join(format!("fault-{mode:?}")), syncs[0], mode);
    }
}

/// A torn write can leave any subset of the magic unchanged, even the first byte.
#[test]
fn every_torn_magic_resumes_only_under_a_record() {
    use crate::layout::{ERASE_FILE, ERASE_RECORD};
    use crate::tests_create::{private_dir, private_file};

    let tmp = TestDir::new("torn-magic");
    let (mut kc, original) = three_slot_wallet(&tmp.wallet());
    erase_wallet(&tmp.wallet(), &mut kc).unwrap();
    for mask in 0..(1 << KEYRING_MAGIC.len()) {
        let dir = private_dir(&tmp.0.join(format!("torn-{mask}")));
        let mut torn = original.clone();
        for (i, byte) in torn[..KEYRING_MAGIC.len()].iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                *byte = 0;
            }
        }
        private_file(&dir.join(KEYRING_FILE), &torn);
        if mask != 0 {
            assert!(erase_wallet(&dir, &mut kc).is_err());
            assert_eq!(fs::read(dir.join(KEYRING_FILE)).unwrap(), torn);
        }
        private_file(&dir.join(ERASE_FILE), ERASE_RECORD);
        assert_eq!(erase_wallet(&dir, &mut kc), Ok(()), "mask {mask:04b}");
        assert_erased(&dir);
    }
}

/// Unlink removes the name, so keep descriptors to verify the bytes of each individual file.
#[test]
fn both_temporary_fixtures_wipe_every_populated_file_before_unlink() {
    use crate::layout::{ERASE_TEMP_FILE, KEYRING_TEMP_FILE};
    use crate::tests_crash_fixtures::{start_wallet, Erase};
    use crate::tests_crash_targets::TEMP;

    for start in [Erase::InterruptedCreateTemps, Erase::ResumedWithTemps] {
        let mut case = start_wallet(start);
        let mut files = case.files();
        let erase_temp = case.dir.join(ERASE_TEMP_FILE);
        files.insert(erase_temp.clone(), fs::read(&erase_temp).unwrap());
        for temp in [TEMP, KEYRING_TEMP_FILE, ERASE_TEMP_FILE] {
            assert!(files.contains_key(&case.dir.join(temp)));
        }
        files.remove(&case.dir.join(crate::layout::ERASE_FILE));
        let held: Vec<_> = files.keys().map(|path| File::open(path).unwrap()).collect();
        erase_wallet(&case.dir, &mut case.kc).unwrap();
        for ((path, before), mut fd) in files.into_iter().zip(held) {
            let mut bytes = Vec::new();
            fd.read_to_end(&mut bytes).unwrap();
            assert!(before.iter().any(|&b| b != 0));
            assert_eq!(bytes.len(), before.len(), "{path:?}");
            assert!(bytes.iter().all(|&b| b == 0), "{path:?}");
        }
    }
}
