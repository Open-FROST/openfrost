//! Boundary canary tests proving zero secret or password leakage on disk, in Debug or in Display.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ofw_codec::hex;
use ofw_keyslot::{MissingFloor, Password};
use ofw_secret::Secret;
use ofw_wallet::{KeychainKind, WalletNetwork, WalletStore};

use crate::keychain::{pwslot_account, KeychainBackend, KeychainDomain, MemoryKeychain};
use crate::record::RecordKey;
use crate::tests_snapshot::{state_with_label, DESC_A, DESC_B};
use crate::unlock::{CreateAuth, Reauth};
use crate::wallet_create::create_wallet;
use crate::wallet_dir::{open_with_password, probe_wallet};
use crate::wallet_session::OpenedWallet;
use crate::{BackupWarning, FormatError, KeychainError, StorageError};

static CANARY_ID: AtomicU64 = AtomicU64::new(0);
const T0: u64 = 1_750_000_000;

struct CanaryDir(PathBuf);

impl CanaryDir {
    fn new() -> Self {
        let id = CANARY_ID.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("ofw-st-canary-{}-{id}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for CanaryDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn assert_no_canary(label: &str, haystack: &[u8], canaries: &[Vec<u8>]) {
    for raw in canaries {
        let lower = hex::encode(raw);
        let upper = lower.to_ascii_uppercase();
        assert!(
            !contains_subslice(haystack, raw),
            "{label} leaked raw canary"
        );
        assert!(
            !contains_subslice(haystack, lower.as_bytes()),
            "{label} leaked hex"
        );
        assert!(
            !contains_subslice(haystack, upper.as_bytes()),
            "{label} leaked HEX"
        );
    }
}

fn collect_all_file_bytes(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_all_file_bytes(&path, out);
        } else {
            let label = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push((label, fs::read(&path).unwrap()));
        }
    }
}

fn collect_keychain_canaries(w: &OpenedWallet, kc: &MemoryKeychain, out: &mut Vec<Vec<u8>>) {
    for slot in w.slot_ids().unwrap() {
        let acct = pwslot_account(w.store_id(), slot);
        if let Some(s) = kc.get(KeychainDomain::UnlockSecret, &acct).unwrap() {
            out.push(s.as_bytes().to_vec());
        }
    }
}

fn populate_canary_wallet(
    wdir: &Path,
    pass: &Password,
    kc: &mut MemoryKeychain,
) -> (OpenedWallet, String, Vec<Vec<u8>>) {
    let auth = CreateAuth::KeychainWithPasswordFallback {
        typed: pass,
        retyped: pass,
    };
    let auth_dbg = format!("{auth:?}");
    let mut w = create_wallet(wdir, auth, kc, T0).unwrap();
    let (sec, snap, cfg, ev) = (
        b"CANARY-RPC-SECRET-8b1d3e5f",
        b"CANARY-WALLET-SNAPSHOT-0a1b",
        b"CANARY-CONFIG-BLOB-4c5d",
        b"CANARY-EVENT-DATA-6e7f",
    );
    w.save_snapshot(snap, T0 + 1).unwrap();
    let sk = RecordKey::parse("rpc.cookie").unwrap();
    w.put_secret(sk, Secret::from_bytes(sec), T0 + 2).unwrap();
    w.put_config(RecordKey::parse("backend").unwrap(), cfg.to_vec(), T0 + 3)
        .unwrap();
    w.append_event(RecordKey::parse("audit").unwrap(), ev.to_vec(), T0 + 4)
        .unwrap();
    let mut canaries = vec![sec.to_vec(), snap.to_vec(), cfg.to_vec(), ev.to_vec()];
    collect_keychain_canaries(&w, kc, &mut canaries);
    (w, auth_dbg, canaries)
}

#[test]
fn disk_files_debug_and_errors_never_leak_secrets_or_hex() {
    let tmp = CanaryDir::new();
    let wdir = tmp.0.join("wallet");
    let mut kc = MemoryKeychain::new();
    let pass_bytes = b"CANARY-PASS-7f9a2c4e-9876";
    let pass = Password::from_bytes(pass_bytes).unwrap();
    let (w, auth_dbg, mut canaries) = populate_canary_wallet(&wdir, &pass, &mut kc);
    canaries.push(pass_bytes.to_vec());

    for (lbl, txt) in [
        ("CreateAuth", auth_dbg),
        ("Reauth", format!("{:?}", Reauth::Password(&pass))),
        ("OpenedWallet", format!("{w:?}")),
        ("MemoryKeychain", format!("{kc:?}")),
    ] {
        assert_no_canary(lbl, txt.as_bytes(), &canaries);
    }
    drop(w);
    verify_disk_and_wrong_pass_redaction(&wdir, &mut kc, &mut canaries);
}

fn verify_disk_and_wrong_pass_redaction(
    wdir: &Path,
    kc: &mut MemoryKeychain,
    canaries: &mut Vec<Vec<u8>>,
) {
    let probe = probe_wallet(wdir, kc).unwrap();
    assert_no_canary("WalletProbe", format!("{probe:?}").as_bytes(), canaries);
    let mut files = Vec::new();
    collect_all_file_bytes(wdir, &mut files);
    assert!(files.len() >= 2);
    for (label, bytes) in &files {
        assert_no_canary(label, bytes, canaries);
    }
    let wrong_raw = b"CANARY-WRONG-PASS-9999";
    canaries.push(wrong_raw.to_vec());
    let wrong = Password::from_bytes(wrong_raw).unwrap();
    let err = open_with_password(wdir, &wrong, kc, MissingFloor::Refuse).unwrap_err();
    assert_no_canary("WrongCreds Display", err.to_string().as_bytes(), canaries);
    assert_no_canary("WrongCreds Debug", format!("{err:?}").as_bytes(), canaries);
}

#[test]
fn error_display_and_debug_never_embed_paths_or_secrets() {
    let errors = [
        StorageError::Locked,
        StorageError::Poisoned,
        StorageError::InUse,
        StorageError::NotFound,
        StorageError::AlreadyExists,
        StorageError::MissingFloor,
        StorageError::BelowFloor,
        StorageError::WrongCredentials,
        StorageError::NoKeychainSlot,
        StorageError::UnsupportedFactor,
        StorageError::InvalidInput,
        StorageError::WalletMismatch,
        StorageError::Io("write_state", std::io::ErrorKind::PermissionDenied),
        StorageError::Keychain(KeychainError::AuthFailed),
        StorageError::Format(FormatError::BadMagic),
        StorageError::AuthFailed,
        StorageError::Entropy,
    ];
    for err in errors {
        let text = format!("{err} | {err:?}");
        assert!(!text.contains('/') && !text.contains('\\'));
    }
    let warn = BackupWarning::TimeMachineExclusionFailed(std::io::ErrorKind::Unsupported);
    assert!(!warn.to_string().contains('/'));
}

fn snapshot_canaries(desc_text: &str, label: &str) -> (ofw_wallet::WalletState, Vec<Vec<u8>>) {
    let state = state_with_label(WalletNetwork::Signet, desc_text, Some(label));
    let addr = state
        .derivation()
        .address_at(KeychainKind::External, 0)
        .unwrap()
        .to_string();
    let desc = state.derivation().descriptor().to_canonical_string();
    let canaries = vec![
        label.as_bytes().to_vec(),
        addr.as_bytes().to_vec(),
        desc.as_bytes().to_vec(),
    ];
    (state, canaries)
}

#[test]
fn wallet_snapshot_store_redacts_descriptor_address_and_label_everywhere() {
    let tmp = CanaryDir::new();
    let (wdir, mut kc) = (tmp.0.join("wallet"), MemoryKeychain::new());
    let (state, mut canaries) = snapshot_canaries(DESC_A, "CANARY-BIP329-LABEL-7e4a");
    let (wrong, wrong_canaries) = snapshot_canaries(DESC_B, "CANARY-WRONG-LABEL-9c1b");
    canaries.extend(wrong_canaries);
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let mut store = opened.wallet_store(T0 + 1);
    store.save(&state).unwrap();
    let store_dbg = format!("{store:?}");
    let mismatch = store.save(&wrong).unwrap_err();
    for (name, text) in [
        ("WalletSnapshotStore Debug", store_dbg),
        ("OpenedWallet Debug", format!("{opened:?}")),
        ("WalletData Debug", format!("{:?}", opened.states.data)),
        ("WalletMismatch Display", mismatch.to_string()),
        ("WalletMismatch Debug", format!("{mismatch:?}")),
    ] {
        assert_no_canary(name, text.as_bytes(), &canaries);
        assert!(!text.contains('/') && !text.contains('\\'));
    }
    drop(opened);
    let mut files = Vec::new();
    collect_all_file_bytes(&wdir, &mut files);
    assert!(files.len() >= 2);
    for (name, bytes) in &files {
        assert_no_canary(name, bytes, &canaries);
    }
}
