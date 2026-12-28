//! Tests for wallet creation, probing, unlock fallback, leftover staging cleanup and version floor.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_keyslot::{MissingFloor, Password};

use crate::keychain::{
    floor_account, pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
};
use crate::record::RecordKey;
use crate::unlock::{staging_account_for_dir, CreateAuth, Reauth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, open_with_password, probe_wallet};
use crate::StorageError;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
pub(crate) const T0: u64 = 1_750_000_000;

pub(crate) struct TestDir(pub(crate) PathBuf);

impl TestDir {
    pub(crate) fn new(name: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ofw-st-lc-{name}-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(crate) fn wallet(&self) -> PathBuf {
        self.0.join("wallet")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn pw(s: &str) -> Password {
    Password::from_bytes(s.as_bytes()).unwrap()
}

#[test]
fn create_probe_and_open_with_keychain_and_fallback_password() {
    let dir = TestDir::new("fallback");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    assert_eq!(probe_wallet(&wdir, &kc).unwrap(), WalletProbe::Empty);
    let pass = pw("correct-horse-fallback-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    let mut w = create_wallet(&wdir, auth, &mut kc, T0).expect("create fallback");
    w.save_snapshot(b"snap-v1", T0 + 10).unwrap();
    let cfg = RecordKey::parse("backend").unwrap();
    w.put_config(cfg, b"core".to_vec(), T0 + 11).unwrap();
    let ev = RecordKey::parse("sync").unwrap();
    assert!(w.append_event(ev, b"ok".to_vec(), T0 + 12).unwrap() >= 1);
    drop(w);
    verify_fallback_reopens(&wdir, &pass, &mut kc);
}

fn verify_fallback_reopens(wdir: &std::path::Path, pass: &Password, kc: &mut MemoryKeychain) {
    let probe = probe_wallet(wdir, kc).unwrap();
    assert!(matches!(
        probe,
        WalletProbe::Locked {
            slot_count: 2,
            has_keychain_unlock: true,
            has_fallback_password: None,
            ..
        }
    ));
    let w1 = open_with_keychain(wdir, kc, MissingFloor::Refuse).unwrap();
    assert_eq!(w1.snapshot(), Some(&b"snap-v1"[..]));
    drop(w1);
    let bad = open_with_password(wdir, &pw("wrong-pass-1"), kc, MissingFloor::Refuse);
    assert_eq!(bad.unwrap_err(), StorageError::WrongCredentials);
    let w2 = open_with_password(wdir, pass, kc, MissingFloor::Refuse).unwrap();
    assert_eq!(w2.events().len(), 1);
}

#[test]
fn password_only_wallet_works_with_no_keychain() {
    let dir = TestDir::new("nokc");
    let (wdir, mut none) = (dir.wallet(), NoKeychain);
    let pass = pw("standalone-password-1");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };
    let mut w = create_wallet(&wdir, auth, &mut none, T0).unwrap();
    w.save_snapshot(b"solo", T0 + 1).unwrap();
    drop(w);
    let reopened = open_with_password(&wdir, &pass, &mut none, MissingFloor::Refuse).unwrap();
    assert_eq!(reopened.snapshot(), Some(&b"solo"[..]));
}

#[test]
fn leftover_staging_secret_is_deleted_and_never_restores_keychain_unlock() {
    let dir = TestDir::new("staging");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let (store_id, slot_id) = (w.store_id(), w.slot_ids().unwrap()[0]);
    drop(w);

    let dom = KeychainDomain::UnlockSecret;
    let live = pwslot_account(store_id, slot_id);
    let staged = staging_account_for_dir(&wdir).unwrap();
    let secret = kc.get(dom, &live).unwrap().unwrap();
    kc.set(dom, &staged, secret.as_bytes()).unwrap();
    kc.delete(dom, &live).unwrap();

    let probe = probe_wallet(&wdir, &kc).unwrap();
    assert!(matches!(
        probe,
        WalletProbe::Locked {
            has_keychain_unlock: false,
            has_fallback_password: None,
            ..
        }
    ));
    let opened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse);
    assert_eq!(opened.err(), Some(StorageError::NoKeychainSlot));
    assert!(kc.get(dom, &live).unwrap().is_none() && kc.get(dom, &staged).unwrap().is_none());
}

#[test]
fn desktop_floor_blocks_rollback() {
    let dir = TestDir::new("rollback");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let old_keyring = fs::read(wdir.join("keyring")).unwrap();
    let fallback = pw("fallback-password-1");
    (w.add_password_slot(Reauth::Keychain, &fallback, &fallback, &mut kc)).unwrap();
    drop(w);
    fs::write(wdir.join("keyring"), &old_keyring).unwrap();
    let err = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap_err();
    assert_eq!(err, StorageError::BelowFloor);
}

#[test]
fn desktop_floor_requires_confirmation_when_missing() {
    let dir = TestDir::new("missing-floor");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let id = w.store_id();
    drop(w);
    let acct = floor_account(id);
    kc.delete(KeychainDomain::VersionFloor, &acct).unwrap();
    let err = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap_err();
    assert_eq!(err, StorageError::MissingFloor);
    let ok = open_with_keychain(&wdir, &mut kc, MissingFloor::Accept).unwrap();
    assert_eq!(ok.store_id(), id);
    assert!(kc
        .get(KeychainDomain::VersionFloor, &acct)
        .unwrap()
        .is_some());
}
