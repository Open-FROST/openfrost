//! Tests for [`WalletSnapshotStore`]: lifecycle, identity checks, clocks and state errors.

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;
use ofw_wallet::{
    Bip329Type, Checkpoint, DerivationState, KeychainKind, LabelStore, WalletDescriptor,
    WalletError, WalletNetwork, WalletState, WalletStore, SNAPSHOT_VERSION,
};

use crate::layout::{ERASE_FILE, ERASE_RECORD};
use crate::tests_create::private_file;
use crate::tests_lifecycle::{TestDir, T0};
use crate::{
    create_wallet, erase_wallet, open_with_keychain, CreateAuth, FormatError, MemoryKeychain,
    StorageError,
};

pub(crate) const DESC_A: &str =
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)";
pub(crate) const DESC_B: &str =
    "tr([cafe0123]c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5)";

pub(crate) fn state_with_label(
    network: WalletNetwork,
    desc_text: &str,
    label: Option<&str>,
) -> WalletState {
    let desc = WalletDescriptor::parse(desc_text, network).unwrap();
    let deriv = DerivationState::new(desc, 2).unwrap();
    let addr = deriv.address_at(KeychainKind::External, 0).unwrap();
    let mut state = WalletState::new(deriv, 0, Checkpoint::genesis(network)).unwrap();
    if let Some(text) = label {
        let mut labels = LabelStore::new(network);
        labels
            .set_label(Bip329Type::Addr, &addr.to_string(), None, text)
            .unwrap();
        state.replace_labels(labels).unwrap();
    }
    state
}

fn raw_header(version: u32, net: &[u8], desc: Option<&[u8]>) -> Vec<u8> {
    let mut out = b"OFWS".to_vec();
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(net.len() as u32).to_le_bytes());
    out.extend_from_slice(net);
    if let Some(desc) = desc {
        out.extend_from_slice(&(desc.len() as u32).to_le_bytes());
        out.extend_from_slice(desc);
    }
    out
}

#[test]
fn empty_folder_loads_none_then_saves_updates_and_reopens_wallet_state() {
    let dir = TestDir::new("ws-roundtrip");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    assert_eq!(opened.wallet_store(T0 + 1).load(), Ok(None));

    let v1 = state_with_label(WalletNetwork::Signet, DESC_A, Some("first-label"));
    opened.wallet_store(T0 + 2).save(&v1).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 3).load().unwrap().unwrap(),
        v1.to_snapshot_bytes()
    );

    let v2 = state_with_label(WalletNetwork::Signet, DESC_A, Some("second-label"));
    opened.wallet_store(T0 + 4).save(&v2).unwrap();
    drop(opened);

    let mut reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    let bytes = reopened.wallet_store(T0 + 5).load().unwrap().unwrap();
    let restored = WalletState::from_snapshot_bytes(&bytes, WalletNetwork::Signet).unwrap();
    assert_eq!(restored.to_snapshot_bytes(), v2.to_snapshot_bytes());
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, WalletNetwork::Regtest).unwrap_err(),
        WalletError::WrongNetwork
    );
}

#[test]
fn locked_wallet_is_an_error_on_load_and_save_never_none() {
    let dir = TestDir::new("ws-locked");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let state = state_with_label(WalletNetwork::Signet, DESC_A, Some("locked-test"));

    let mut empty = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    empty.lock();
    assert_eq!(empty.wallet_store(T0 + 1).load(), Err(StorageError::Locked));
    assert_eq!(
        empty.wallet_store(T0 + 1).save(&state),
        Err(StorageError::Locked)
    );
    drop(empty);

    let mut saved = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    saved.wallet_store(T0 + 2).save(&state).unwrap();
    saved.lock();
    assert_eq!(saved.wallet_store(T0 + 3).load(), Err(StorageError::Locked));
    assert_eq!(
        saved.wallet_store(T0 + 3).save(&state),
        Err(StorageError::Locked)
    );
}

#[test]
fn poisoned_wallet_is_an_error_on_load_and_save_never_none() {
    let dir = TestDir::new("ws-poisoned");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let v1 = state_with_label(WalletNetwork::Signet, DESC_A, Some("before-poison"));
    opened.wallet_store(T0 + 1).save(&v1).unwrap();

    let v2 = state_with_label(WalletNetwork::Signet, DESC_A, Some("after-poison"));
    opened.states.set_fail_next_post_sync(true);
    assert_eq!(
        opened.wallet_store(T0 + 2).save(&v2),
        Err(StorageError::Poisoned)
    );
    assert_eq!(
        opened.wallet_store(T0 + 3).load(),
        Err(StorageError::Poisoned)
    );
    assert_eq!(
        opened.wallet_store(T0 + 4).save(&v2),
        Err(StorageError::Poisoned)
    );
    drop(opened);

    let mut reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(
        reopened.wallet_store(T0 + 5).load().unwrap().unwrap(),
        v2.to_snapshot_bytes()
    );
}

#[test]
fn erased_and_erase_pending_folders_never_open_as_empty_wallet() {
    let dir = TestDir::new("ws-erased");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let v1 = state_with_label(WalletNetwork::Signet, DESC_A, None);
    opened.wallet_store(T0 + 1).save(&v1).unwrap();
    drop(opened);

    private_file(&wdir.join(ERASE_FILE), ERASE_RECORD);
    assert_eq!(
        open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::ErasePending
    );

    erase_wallet(&wdir, &mut kc).unwrap();
    assert_eq!(
        open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap_err(),
        StorageError::NotFound
    );
}

#[test]
fn save_refuses_different_descriptor_on_same_network_before_writing() {
    let dir = TestDir::new("ws-wrong-desc");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let wallet_a = state_with_label(WalletNetwork::Signet, DESC_A, Some("wallet-a"));
    opened.wallet_store(T0 + 1).save(&wallet_a).unwrap();
    let (seq_before, clock_before) = (opened.states.data.next_seq, opened.rekey_clock());

    let wallet_b = state_with_label(WalletNetwork::Signet, DESC_B, Some("wallet-b"));
    assert_eq!(
        opened.wallet_store(T0 + 99).save(&wallet_b),
        Err(StorageError::WalletMismatch)
    );
    assert_eq!(opened.states.data.next_seq, seq_before);
    assert_eq!(opened.rekey_clock(), clock_before);
    drop(opened);

    let mut reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(
        reopened.wallet_store(T0 + 100).load().unwrap().unwrap(),
        wallet_a.to_snapshot_bytes()
    );
}

#[test]
fn save_refuses_different_network_with_same_descriptor_before_writing() {
    let dir = TestDir::new("ws-wrong-net");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let signet = state_with_label(WalletNetwork::Signet, DESC_A, Some("signet-wallet"));
    opened.wallet_store(T0 + 1).save(&signet).unwrap();
    let seq_before = opened.states.data.next_seq;

    let regtest = state_with_label(WalletNetwork::Regtest, DESC_A, Some("regtest-wallet"));
    let main = state_with_label(WalletNetwork::Main, DESC_A, Some("main-wallet"));
    assert_eq!(
        opened.wallet_store(T0 + 2).save(&regtest),
        Err(StorageError::WalletMismatch)
    );
    assert_eq!(
        opened.wallet_store(T0 + 3).save(&main),
        Err(StorageError::WalletMismatch)
    );
    assert_eq!(opened.states.data.next_seq, seq_before);
    assert_eq!(
        opened.wallet_store(T0 + 4).load().unwrap().unwrap(),
        signet.to_snapshot_bytes()
    );
}

#[test]
fn save_refuses_unrecognized_or_non_canonical_existing_snapshot() {
    let dir = TestDir::new("ws-bad-existing");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let valid = state_with_label(WalletNetwork::Main, DESC_A, None);
    let wrong_ver = raw_header(SNAPSHOT_VERSION + 1, b"main", None);
    let alias_net = raw_header(SNAPSHOT_VERSION, b"bitcoin", None);
    let no_checksum = raw_header(SNAPSHOT_VERSION, b"main", Some(DESC_A.as_bytes()));
    let truncated = raw_header(SNAPSHOT_VERSION, b"main", None);

    let cases: [(&[u8], FormatError); 6] = [
        (b"tiny", FormatError::TooShort),
        (b"BAD!1234", FormatError::BadMagic),
        (&wrong_ver, FormatError::UnsupportedVersion),
        (&alias_net, FormatError::InvalidSnapshot),
        (&no_checksum, FormatError::InvalidSnapshot),
        (&truncated, FormatError::Truncated),
    ];
    for (idx, (raw, expected)) in cases.into_iter().enumerate() {
        opened.save_snapshot(raw, T0 + idx as u64 + 1).unwrap();
        let seq_before = opened.states.data.next_seq;
        assert_eq!(
            opened.wallet_store(T0 + 50).save(&valid),
            Err(StorageError::Format(expected))
        );
        assert_eq!(opened.states.data.next_seq, seq_before);
        assert_eq!(opened.snapshot(), Some(raw));
    }
}

#[test]
fn wrong_clocks_keep_rekey_clock_monotone_and_reopen_cleanly() {
    let dir = TestDir::new("ws-clocks");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let v1 = state_with_label(WalletNetwork::Signet, DESC_A, Some("c1"));
    let v2 = state_with_label(WalletNetwork::Signet, DESC_A, Some("c2"));
    let v3 = state_with_label(WalletNetwork::Signet, DESC_A, Some("c3"));

    {
        let mut store = opened.wallet_store(0);
        store.save(&v1).unwrap();
        store.set_now_unix(T0 - 100);
        store.save(&v2).unwrap();
    }
    assert_eq!(opened.rekey_clock().unwrap().latest_clock, T0 as i64);

    opened.wallet_store(u64::MAX).save(&v3).unwrap();
    assert_eq!(opened.rekey_clock().unwrap().latest_clock, i64::MAX);
    drop(opened);

    let mut reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(reopened.rekey_clock().unwrap().latest_clock, i64::MAX);
    assert_eq!(
        reopened.wallet_store(T0).load().unwrap().unwrap(),
        v3.to_snapshot_bytes()
    );
}
