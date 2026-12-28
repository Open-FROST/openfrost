//! Identity continuity and fixed-v1 header tests for [`crate::WalletSnapshotStore`].

#![forbid(unsafe_code)]

use ofw_keyslot::MissingFloor;
use ofw_wallet::{WalletNetwork, WalletStore};

use crate::tests_lifecycle::{TestDir, T0};
use crate::tests_snapshot::{state_with_label, DESC_A, DESC_B};
use crate::{
    create_wallet, open_with_keychain, CreateAuth, FormatError, MemoryKeychain, StorageError,
};

const WIRE_SNAPSHOT_V1: u32 = 1;
const DESC_A_CANONICAL: &str =
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)#0e9f052k";
const FIXED_V1_SIGNET_A: &[u8] = concat!(
    "OFWS\x01\x00\x00\x00",
    "\x06\x00\x00\x00signet",
    "\x57\x00\x00\x00",
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)#0e9f052k",
    "tail"
)
.as_bytes();
const FIXED_V2_SIGNET_A: &[u8] = concat!(
    "OFWS\x02\x00\x00\x00",
    "\x06\x00\x00\x00signet",
    "\x57\x00\x00\x00",
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)#0e9f052k",
    "tail"
)
.as_bytes();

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

fn truncated_desc_header() -> Vec<u8> {
    let mut out = raw_header(WIRE_SNAPSHOT_V1, b"main", None);
    out.extend_from_slice(&100u32.to_le_bytes());
    out.extend_from_slice(b"abc");
    out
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
fn fixed_v1_header_bytes_enforce_identity_and_reject_v2() {
    let dir = TestDir::new("ws-fixed-v1");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let signet_a = state_with_label(WalletNetwork::Signet, DESC_A, Some("match"));
    let signet_b = state_with_label(WalletNetwork::Signet, DESC_B, Some("other"));
    let regtest_a = state_with_label(WalletNetwork::Regtest, DESC_A, Some("regtest"));

    opened.save_snapshot(FIXED_V1_SIGNET_A, T0 + 1).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 2).save(&signet_b),
        Err(StorageError::WalletMismatch)
    );
    assert_eq!(
        opened.wallet_store(T0 + 3).save(&regtest_a),
        Err(StorageError::WalletMismatch)
    );
    opened.wallet_store(T0 + 4).save(&signet_a).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 5).load().unwrap().unwrap(),
        signet_a.to_snapshot_bytes()
    );

    opened.save_snapshot(FIXED_V2_SIGNET_A, T0 + 6).unwrap();
    assert_eq!(
        opened.wallet_store(T0 + 7).save(&signet_a),
        Err(StorageError::Format(FormatError::UnsupportedVersion))
    );
}

fn bad_header_cases() -> Vec<(Vec<u8>, StorageError)> {
    let alias_net = raw_header(
        WIRE_SNAPSHOT_V1,
        b"bitcoin",
        Some(DESC_A_CANONICAL.as_bytes()),
    );
    let no_checksum = raw_header(WIRE_SNAPSHOT_V1, b"main", Some(DESC_A.as_bytes()));
    let missing_desc = raw_header(WIRE_SNAPSHOT_V1, b"main", None);
    vec![
        (b"tiny".to_vec(), FormatError::TooShort.into()),
        (b"BAD!1234".to_vec(), FormatError::BadMagic.into()),
        (
            FIXED_V2_SIGNET_A.to_vec(),
            FormatError::UnsupportedVersion.into(),
        ),
        (missing_desc, FormatError::Truncated.into()),
        (truncated_desc_header(), FormatError::Truncated.into()),
        (alias_net, StorageError::WalletMismatch),
        (no_checksum, StorageError::WalletMismatch),
    ]
}

#[test]
fn save_refuses_unwalkable_or_non_canonical_existing_snapshot() {
    let dir = TestDir::new("ws-bad-existing");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut opened = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let valid = state_with_label(WalletNetwork::Main, DESC_A, None);

    for (idx, (raw, expected)) in bad_header_cases().into_iter().enumerate() {
        opened.save_snapshot(&raw, T0 + idx as u64 + 1).unwrap();
        let seq_before = opened.states.data.next_seq;
        assert_eq!(opened.wallet_store(T0 + 50).save(&valid), Err(expected));
        assert_eq!(opened.states.data.next_seq, seq_before);
        assert_eq!(opened.snapshot(), Some(raw.as_slice()));
    }
}
