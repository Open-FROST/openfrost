//! Crash sweeps, post-failure retry and folder-rollback tests for [`crate::WalletSnapshotStore`].

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::MissingFloor;
use ofw_wallet::{WalletNetwork, WalletState, WalletStore};

use crate::fault::plan::{Call, Mode};
use crate::keychain::{floor_account, KeychainBackend, KeychainDomain};
use crate::layout::{KEYRING_FILE, STATE_FILE};
use crate::tests_crash_support::{describe, every_target, planned, Case};
use crate::tests_crash_targets::{check, ACTIVE, STATE, TEMP};
use crate::tests_create::{private_dir, private_file};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::tests_snapshot::{state_with_label, DESC_A};
use crate::{
    create_wallet, open_with_keychain, open_with_password, CreateAuth, MemoryKeychain, NoKeychain,
    OpenedWallet, Reauth, StorageError,
};

const GEN1_DIR: &str = "state-0000000000000001";
const GEN2_DIR: &str = "state-0000000000000002";
const PASS1: &str = "rollback-pass-slot-1";
const PASS2: &str = "rollback-pass-slot-2";

fn v1_state() -> WalletState {
    state_with_label(WalletNetwork::Signet, DESC_A, Some("crash-v1"))
}

fn v2_state() -> WalletState {
    state_with_label(WalletNetwork::Signet, DESC_A, Some("crash-v2"))
}

fn seeded_case() -> (Case, OpenedWallet) {
    let mut case = Case::new("ws-crash", false);
    let mut w = create_wallet(&case.dir, CreateAuth::Keychain, &mut case.kc, T0).unwrap();
    w.wallet_store(T0 + 1).save(&v1_state()).unwrap();
    (case, w)
}

fn reopen_and_restore(case: &mut Case) -> WalletState {
    let mut opened = open_with_keychain(&case.dir, &mut case.kc, MissingFloor::Refuse).unwrap();
    let bytes = opened.wallet_store(T0 + 10).load().unwrap().unwrap();
    WalletState::from_snapshot_bytes(&bytes, WalletNetwork::Signet).unwrap()
}

fn save_at(target: Option<(usize, Mode)>, retry: bool) -> Vec<Call> {
    let (mut case, mut w) = seeded_case();
    let (v1, v2) = (v1_state(), v2_state());
    let (res, calls) = planned(target, &mut case, |_| w.wallet_store(T0 + 2).save(&v2));
    let expected = match target {
        None => {
            res.unwrap();
            assert_eq!(
                w.wallet_store(T0 + 3).load().unwrap().unwrap(),
                v2.to_snapshot_bytes()
            );
            v2
        }
        Some(target) => verify_faulted(&mut w, target, res, &calls, &v1, &v2, retry),
    };
    drop(w);
    assert_eq!(
        reopen_and_restore(&mut case).to_snapshot_bytes(),
        expected.to_snapshot_bytes()
    );
    calls
}

fn verify_faulted(
    w: &mut OpenedWallet,
    target: (usize, Mode),
    res: Result<(), StorageError>,
    calls: &[Call],
    v1: &WalletState,
    v2: &WalletState,
    retry: bool,
) -> WalletState {
    let trace = describe("wallet store save", target, calls);
    let renamed = calls[..target.0].iter().any(|c| c.op == "rename");
    assert!(res.is_err(), "{trace}");
    assert_eq!(res == Err(StorageError::Poisoned), renamed, "{trace}");
    if renamed {
        assert_eq!(w.wallet_store(T0 + 3).load(), Err(StorageError::Poisoned));
        assert_eq!(w.wallet_store(T0 + 3).save(v2), Err(StorageError::Poisoned));
        return v2.clone();
    }
    assert_eq!(
        w.wallet_store(T0 + 3).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );
    if retry {
        w.wallet_store(T0 + 4).save(v2).unwrap();
        return v2.clone();
    }
    v1.clone()
}

#[test]
fn every_call_of_a_wallet_store_save_keeps_complete_old_or_new_snapshot() {
    let calls = save_at(None, false);
    check(&calls, &[TEMP, ACTIVE, ACTIVE], "wallet store save");
    every_target(&calls, 0, |target| save_at(Some(target), false));
    every_target(&calls, 0, |target| save_at(Some(target), true));
}

fn copy_wallet_gen(src: &Path, dst: &Path, gen_dir: &str) {
    private_dir(dst);
    private_file(
        &dst.join(KEYRING_FILE),
        &fs::read(src.join(KEYRING_FILE)).unwrap(),
    );
    private_dir(&dst.join(gen_dir));
    let state_rel = Path::new(gen_dir).join(STATE_FILE);
    private_file(
        &dst.join(&state_rel),
        &fs::read(src.join(&state_rel)).unwrap(),
    );
}

fn setup_two_generations(dir: &TestDir, kc: &mut MemoryKeychain) -> (WalletState, WalletState) {
    let (p1, p2) = (pw(PASS1), pw(PASS2));
    let auth = CreateAuth::Password {
        typed: &p1,
        retyped: &p1,
    };
    let mut w = create_wallet(&dir.wallet(), auth, kc, T0).unwrap();
    let (v1, v2) = (v1_state(), v2_state());
    w.wallet_store(T0 + 1).save(&v1).unwrap();
    copy_wallet_gen(&dir.wallet(), &dir.0.join("old-gen1"), GEN1_DIR);

    let slot = w.slot_ids().unwrap()[0];
    w.replace_password_slot(Reauth::Password(&p1), slot, &p2, &p2, kc, T0 + 10)
        .unwrap();
    w.wallet_store(T0 + 11).save(&v2).unwrap();
    (v1, v2)
}

#[test]
fn folder_rollback_across_generations_uses_keychain_floor_when_present() {
    let dir = TestDir::new("ws-rollback-gen");
    let mut kc = MemoryKeychain::new();
    let (v1, _) = setup_two_generations(&dir, &mut kc);
    let old = dir.0.join("old-gen1");
    let p1 = pw(PASS1);

    assert_eq!(
        open_with_password(&old, &p1, &mut kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::BelowFloor
    );
    let mut empty_kc = MemoryKeychain::new();
    assert_eq!(
        open_with_password(&old, &p1, &mut empty_kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::MissingFloor
    );
    let mut no_kc = NoKeychain;
    let mut opened = open_with_password(&old, &p1, &mut no_kc, MissingFloor::Refuse).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 20).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );
}

#[test]
fn cross_generation_state_swap_fails_authentication_even_without_floor() {
    let dir = TestDir::new("ws-cross-gen-swap");
    let mut kc = MemoryKeychain::new();
    setup_two_generations(&dir, &mut kc);
    let old_state = fs::read(dir.0.join("old-gen1").join(GEN1_DIR).join(STATE_FILE)).unwrap();
    private_file(&dir.wallet().join(GEN2_DIR).join(STATE_FILE), &old_state);

    let mut no_kc = NoKeychain;
    assert_eq!(
        open_with_password(&dir.wallet(), &pw(PASS2), &mut no_kc, MissingFloor::Refuse)
            .unwrap_err(),
        StorageError::AuthFailed
    );
}

#[test]
fn same_generation_state_rollback_still_authenticates_until_rekey() {
    let dir = TestDir::new("ws-rollback-same-gen");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (v1, v2) = (v1_state(), v2_state());
    w.wallet_store(T0 + 1).save(&v1).unwrap();
    let old_state = fs::read(wdir.join(STATE)).unwrap();
    w.wallet_store(T0 + 2).save(&v2).unwrap();
    drop(w);

    private_file(&wdir.join(STATE), &old_state);
    let mut reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(
        reopened.wallet_store(T0 + 3).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );
}

#[test]
fn state_rollback_across_password_slot_add_still_opens_older_snapshot() {
    let dir = TestDir::new("ws-rollback-slot-add");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let (p1, p2) = (pw(PASS1), pw(PASS2));
    let auth = CreateAuth::Password {
        typed: &p1,
        retyped: &p1,
    };
    let mut w = create_wallet(&wdir, auth, &mut kc, T0).unwrap();
    let (v1, v2) = (v1_state(), v2_state());
    w.wallet_store(T0 + 1).save(&v1).unwrap();
    let old_state = fs::read(wdir.join(STATE)).unwrap();

    w.add_password_slot(Reauth::Password(&p1), &p2, &p2, &mut kc)
        .unwrap();
    assert_eq!((w.generation(), w.state_gen()), (Some(2), Some(1)));
    w.wallet_store(T0 + 2).save(&v2).unwrap();
    drop(w);

    private_file(&wdir.join(STATE), &old_state);
    let mut reopened = open_with_password(&wdir, &p1, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(
        reopened.wallet_store(T0 + 3).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );
}

#[test]
fn folder_rollback_with_missing_floor_accept_opens_and_writes_floor() {
    let dir = TestDir::new("ws-rollback-accept");
    let mut kc = MemoryKeychain::new();
    let (v1, _) = setup_two_generations(&dir, &mut kc);
    let old = dir.0.join("old-gen1");
    let p1 = pw(PASS1);
    let mut empty_kc = MemoryKeychain::new();

    assert_eq!(
        open_with_password(&old, &p1, &mut empty_kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::MissingFloor
    );
    assert!(empty_kc.is_empty());

    let mut opened = open_with_password(&old, &p1, &mut empty_kc, MissingFloor::Accept).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 21).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );
    let acct = floor_account(opened.store_id());
    let written = empty_kc
        .get(KeychainDomain::VersionFloor, &acct)
        .unwrap()
        .expect("floor written on MissingFloor::Accept");
    assert_eq!(written.as_bytes(), &1u64.to_le_bytes());
}
