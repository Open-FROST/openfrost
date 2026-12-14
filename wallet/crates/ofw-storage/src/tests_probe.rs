//! Regression tests for probe flags without a keychain and for keyrings without password slots.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use ofw_keyslot::{Keyring, MissingFloor, Platform};

use crate::keychain::{
    pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain, NoKeychain,
};
use crate::tests_create::{private_dir, private_file};
use crate::tests_faulty_keychain::{Fault, FaultyKeychain, Op};
use crate::tests_lifecycle::{pw, TestDir, T0};
use crate::unlock::{password_slot_ids, staging_account_for_dir, CreateAuth, WalletProbe};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_keychain, probe_wallet};
use crate::{KeychainError, StorageError};

/// Offset of the first slot's first factor entry: the 120-byte header, slot id and factor count.
const FIRST_FACTOR: usize = 137;
/// Length of a factor entry's kind byte and salt.
const KIND_AND_SALT: usize = 33;
/// The keychain factor kind, whose entry has empty parameters.
const KEYCHAIN_KIND: u8 = 0x06;

fn flags(probe: WalletProbe) -> (bool, Option<bool>) {
    match probe {
        WalletProbe::Locked {
            has_keychain_unlock,
            has_fallback_password,
            ..
        } => (has_keychain_unlock, has_fallback_password),
        other => panic!("unexpected probe {other:?}"),
    }
}

#[test]
fn probe_without_a_keychain_cannot_tell_a_fallback_password_apart() {
    let dir = TestDir::new("probe-nokc");
    let (kc_dir, fb_dir, mut kc) = (dir.0.join("kc"), dir.0.join("fb"), MemoryKeychain::new());
    drop(create_wallet(&kc_dir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let pass = pw("correct-horse-probe-1");
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: &pass,
        retyped: &pass,
    };
    drop(create_wallet(&fb_dir, auth, &mut kc, T0).unwrap());

    assert_eq!(
        flags(probe_wallet(&kc_dir, &kc).unwrap()),
        (true, Some(false))
    );
    assert_eq!(flags(probe_wallet(&fb_dir, &kc).unwrap()), (true, None));
    assert_eq!(
        flags(probe_wallet(&kc_dir, &NoKeychain).unwrap()),
        (false, None)
    );
    assert_eq!(
        flags(probe_wallet(&fb_dir, &NoKeychain).unwrap()),
        (false, None)
    );
}

/// Rewrites a one-slot password keyring so that its only factor is a keychain factor.
fn keychain_kind_keyring(password_keyring: &[u8]) -> Vec<u8> {
    let params_at = FIRST_FACTOR + KIND_AND_SALT;
    let params_len = usize::from(u16::from_le_bytes([
        password_keyring[params_at],
        password_keyring[params_at + 1],
    ]));
    let mut out = password_keyring[..FIRST_FACTOR].to_vec();
    out.push(KEYCHAIN_KIND);
    out.extend_from_slice(&password_keyring[FIRST_FACTOR + 1..params_at]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&password_keyring[params_at + 2 + params_len..]);
    out
}

fn no_password_wallet(dir: &TestDir, kc: &mut MemoryKeychain) -> std::path::PathBuf {
    let source = dir.0.join("source");
    let pass = pw("correct-horse-probe-2");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };
    drop(create_wallet(&source, auth, kc, T0).unwrap());
    let bytes = keychain_kind_keyring(&fs::read(source.join("keyring")).unwrap());
    let keyring = Keyring::parse(&bytes, Platform::Desktop).expect("crafted keyring parses");
    assert!(password_slot_ids(&keyring).is_empty());
    let target = private_dir(&dir.0.join("target"));
    private_file(&target.join("keyring"), &bytes);
    target
}

fn stage_stale_secret(wdir: &Path, kc: &mut MemoryKeychain) -> String {
    let staging = staging_account_for_dir(wdir).unwrap();
    kc.set(KeychainDomain::UnlockSecret, &staging, &[9; 32])
        .unwrap();
    staging
}

#[test]
fn a_keyring_without_password_slots_has_no_keychain_unlock_and_drops_stale_staging() {
    let dir = TestDir::new("probe-nopw");
    let mut kc = MemoryKeychain::new();
    let wdir = no_password_wallet(&dir, &mut kc);
    let staging = stage_stale_secret(&wdir, &mut kc);

    assert_eq!(
        flags(probe_wallet(&wdir, &kc).unwrap()),
        (false, Some(false))
    );
    let opened = open_with_keychain(&wdir, &mut kc, MissingFloor::Accept);
    assert_eq!(opened.err(), Some(StorageError::UnsupportedFactor));
    assert!(kc
        .get(KeychainDomain::UnlockSecret, &staging)
        .unwrap()
        .is_none());
}

#[test]
fn probe_checks_named_items_and_neither_lists_nor_reads_a_secret() {
    let dir = TestDir::new("probe-named");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    drop(create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap());
    let refuse_reads_and_lists = |op, domain, _: &str| match (op, domain) {
        (Op::Get, KeychainDomain::UnlockSecret) | (Op::List, _) => {
            Fault::Fail(KeychainError::AuthFailed)
        }
        _ => Fault::Pass,
    };
    let faulty = FaultyKeychain::new(kc, refuse_reads_and_lists);

    let probe = probe_wallet(&wdir, &faulty).expect("probe neither lists nor reads a secret");
    assert_eq!(flags(probe), (true, Some(false)));
}

/// Turns a finished keychain wallet into one whose create stopped before the promotion.
fn unpromoted_keychain_wallet(dir: &TestDir, kc: &mut MemoryKeychain) -> std::path::PathBuf {
    let wdir = dir.wallet();
    let wallet = create_wallet(&wdir, CreateAuth::Keychain, kc, T0).unwrap();
    let live = pwslot_account(wallet.store_id(), wallet.slot_ids().unwrap()[0]);
    drop(wallet);
    let secret = kc
        .get(KeychainDomain::UnlockSecret, &live)
        .unwrap()
        .unwrap();
    let staging = staging_account_for_dir(&wdir).unwrap();
    kc.set(KeychainDomain::UnlockSecret, &staging, secret.as_bytes())
        .unwrap();
    kc.delete(KeychainDomain::UnlockSecret, &live).unwrap();
    wdir
}

#[test]
fn probe_reports_an_unknown_fallback_unless_every_password_slot_has_its_item() {
    let dir = TestDir::new("probe-unknown");
    let mut kc = MemoryKeychain::new();
    let staged = unpromoted_keychain_wallet(&dir, &mut kc);
    assert_eq!(flags(probe_wallet(&staged, &kc).unwrap()), (true, None));

    let password_dir = dir.0.join("password");
    let pass = pw("correct-horse-probe-3");
    let auth = CreateAuth::Password {
        typed: &pass,
        retyped: &pass,
    };
    drop(create_wallet(&password_dir, auth, &mut kc, T0).unwrap());
    assert_eq!(
        flags(probe_wallet(&password_dir, &kc).unwrap()),
        (false, None)
    );
}
