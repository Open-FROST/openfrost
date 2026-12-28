//! Tests for snapshot wiping in [`Secret`], exact cap agreement and worst-case sealed file size.

#![forbid(unsafe_code)]

use std::fs;

use ofw_keyslot::{MissingFloor, RekeyClock};
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinTarget, ServerName};
use ofw_wallet::{WalletNetwork, WalletStore};

use crate::record::{
    AppendedEvent, RecordKey, WalletData, MAX_CONFIGS_SECTION_BYTES, MAX_CONFIG_VALUE_BYTES,
    MAX_EVENTS_SECTION_BYTES, MAX_EVENT_PAYLOAD_BYTES, MAX_PLAINTEXT_BYTES, MAX_RECORD_KEY_LEN,
    MAX_SEALED_FILE_BYTES, MAX_SECRETS, MAX_SECRET_VALUE_BYTES, MAX_SNAPSHOT_BYTES, MAX_TLS_PINS,
    SEALED_ENVELOPE_OVERHEAD,
};
use crate::seal::{seal_state, unseal_state};
use crate::snapshot::take_wiped_vecs;
use crate::tests_crash_targets::STATE;
use crate::tests_lifecycle::{TestDir, T0};
use crate::tests_snapshot::{state_with_label, DESC_A, DESC_B};
use crate::{
    create_wallet, open_with_keychain, CreateAuth, FormatError, MemoryKeychain, OpenedWallet,
    StorageError,
};

fn assert_zeroed(hook: ofw_secret::DropHook) {
    let snap = hook.lock().unwrap().take().expect("drop hook ran");
    assert!(!snap.bytes.is_empty());
    assert!(snap.bytes.iter().all(|&byte| byte == 0));
}

fn snapshot_hook(wallet: &mut OpenedWallet) -> ofw_secret::DropHook {
    wallet
        .states
        .data
        .snapshot
        .as_mut()
        .expect("snapshot present")
        .1
        .record_on_drop()
}

fn max_dns_name(index: usize) -> ServerName {
    let label = format!("h{index:03}");
    let pad = "a".repeat(61);
    let tail = "b".repeat(62);
    let name = format!("{label}.{pad}.{pad}.{pad}.{tail}");
    assert_eq!(name.len(), 253);
    ServerName::parse(&name).unwrap()
}

fn max_key(prefix: &str, index: usize) -> RecordKey {
    let head = format!("{prefix}{index:03}");
    let pad = "k".repeat(MAX_RECORD_KEY_LEN - head.len());
    RecordKey::parse(&format!("{head}{pad}")).unwrap()
}

fn fill_pins(data: &mut WalletData, seq: &mut u64) {
    for i in 0..MAX_TLS_PINS {
        let target = PinTarget::new(max_dns_name(i), 50002);
        data.pins
            .insert(target.clone(), CertPin::SpkiSha256([0x11; 32]));
        data.pin_seqs.insert(target, *seq);
        *seq += 1;
    }
}

fn fill_secrets(data: &mut WalletData, seq: &mut u64) {
    let val = vec![0x22u8; MAX_SECRET_VALUE_BYTES];
    for i in 0..MAX_SECRETS {
        let key = max_key("s", i);
        data.secrets.insert(key, (*seq, Secret::from_bytes(&val)));
        *seq += 1;
    }
}

fn fill_configs(data: &mut WalletData, seq: &mut u64) {
    let mut left = MAX_CONFIGS_SECTION_BYTES;
    let mut i = 0;
    loop {
        let key = RecordKey::parse(&format!("c{i:03}")).unwrap();
        let overhead = WalletData::keyed_record_encoded_len(&key, 0);
        if left < overhead {
            break;
        }
        let take = (left - overhead).min(MAX_CONFIG_VALUE_BYTES);
        data.configs.insert(key, (*seq, vec![0x33u8; take]));
        left -= overhead + take;
        *seq += 1;
        i += 1;
    }
    assert_eq!(data.configs_encoded_bytes(), MAX_CONFIGS_SECTION_BYTES);
}

fn fill_events(data: &mut WalletData, seq: &mut u64) {
    let topic = RecordKey::parse("ev").unwrap();
    let overhead = WalletData::keyed_record_encoded_len(&topic, 0);
    let mut left = MAX_EVENTS_SECTION_BYTES;
    while left >= overhead {
        let take = (left - overhead).min(MAX_EVENT_PAYLOAD_BYTES);
        data.events.push(AppendedEvent {
            seq: *seq,
            topic: topic.clone(),
            payload: vec![0x44u8; take],
        });
        left -= overhead + take;
        *seq += 1;
    }
    assert_eq!(data.events_encoded_bytes(), MAX_EVENTS_SECTION_BYTES);
}

#[test]
fn stored_snapshot_wipes_on_overwrite_pre_rename_failure_and_lock() {
    let dir = TestDir::new("snap-wipe");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    w.save_snapshot(b"CANARY-SNAP-V1", T0 + 1).unwrap();

    let v1_hook = snapshot_hook(&mut w);
    w.save_snapshot(b"CANARY-SNAP-V2", T0 + 2).unwrap();
    assert_zeroed(v1_hook);

    ofw_secret::watch::take();
    w.states.set_fail_next_pre_sync(true);
    assert!(w.save_snapshot(b"CANARY-SNAP-V3", T0 + 3).is_err());
    let watched = ofw_secret::watch::take();
    let rejected = watched
        .iter()
        .find(|entry| entry.before() == b"CANARY-SNAP-V3")
        .expect("rejected snapshot watched");
    let after = rejected.after();
    assert_eq!(after.len, 0);
    assert_eq!(after.bytes, vec![0u8; b"CANARY-SNAP-V3".len()]);
    assert_eq!(w.snapshot(), Some(&b"CANARY-SNAP-V2"[..]));

    let v2_hook = snapshot_hook(&mut w);
    w.lock();
    assert_zeroed(v2_hook);
}

#[test]
fn dropping_unlocked_wallet_wipes_stored_snapshot_without_lock() {
    let dir = TestDir::new("snap-drop-wipe");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let state = state_with_label(WalletNetwork::Signet, DESC_A, Some("drop-wipe"));
    w.wallet_store(T0 + 1).save(&state).unwrap();

    let hook = snapshot_hook(&mut w);
    drop(w);
    assert_zeroed(hook);
}

#[test]
fn save_encoding_buffer_wipes_on_success_and_mismatch() {
    let dir = TestDir::new("snap-encode-wipe");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let first = state_with_label(WalletNetwork::Signet, DESC_A, Some("wipe-encode-a"));
    let other = state_with_label(WalletNetwork::Signet, DESC_B, Some("wipe-encode-b"));
    let expected_first = first.to_snapshot_bytes();
    let expected_other = other.to_snapshot_bytes();

    take_wiped_vecs();
    w.wallet_store(T0 + 1).save(&first).unwrap();
    let wiped = take_wiped_vecs();
    assert_eq!(wiped.len(), 1);
    assert_eq!(wiped[0].0.as_bytes(), expected_first.as_slice());
    assert_eq!((wiped[0].1, wiped[0].2), (expected_first.len(), true));

    assert_eq!(
        w.wallet_store(T0 + 2).save(&other),
        Err(StorageError::WalletMismatch)
    );
    let wiped = take_wiped_vecs();
    assert_eq!(wiped.len(), 1);
    assert_eq!(wiped[0].0.as_bytes(), expected_other.as_slice());
    assert_eq!((wiped[0].1, wiped[0].2), (expected_other.len(), true));
}

#[test]
fn worst_case_full_snapshot_plus_all_other_sections_fits_sealed_file_cap() {
    let mut data = WalletData::new(RekeyClock::at_rekey(1_750_000_000, 20_254));
    let mut seq = 1;
    let snap = vec![0xA5u8; MAX_SNAPSHOT_BYTES];
    data.snapshot = Some((seq, Secret::from_bytes(&snap)));
    seq += 1;
    fill_pins(&mut data, &mut seq);
    fill_secrets(&mut data, &mut seq);
    fill_configs(&mut data, &mut seq);
    fill_events(&mut data, &mut seq);
    data.next_seq = seq;

    let key = [0x5Au8; 32];
    let sealed = seal_state(&data, None, 1, &key, [0x77u8; 12]).expect("worst case seals");
    assert!(sealed.len() <= MAX_SEALED_FILE_BYTES);
    assert!(sealed.len() - SEALED_ENVELOPE_OVERHEAD <= MAX_PLAINTEXT_BYTES);

    let decoded = unseal_state(&sealed, 1, &key).expect("worst case unseals");
    assert_eq!(
        decoded.snapshot.as_ref().unwrap().1.len(),
        MAX_SNAPSHOT_BYTES
    );
    assert_eq!(decoded.pins.len(), MAX_TLS_PINS);
    assert_eq!(decoded.secrets.len(), MAX_SECRETS);
}

#[test]
fn snapshot_at_exact_cap_and_one_byte_over_on_disk() {
    let dir = TestDir::new("snap-cap");
    let (wdir, mut kc) = (dir.wallet(), MemoryKeychain::new());
    let mut w = create_wallet(&wdir, CreateAuth::Keychain, &mut kc, T0).unwrap();
    let pin = CertPin::SpkiSha256([0xAB; 32]);
    let target = PinTarget::new(ServerName::parse("electrum.example").unwrap(), 50002);
    w.set_pin(target.clone(), pin, T0 + 1).unwrap();
    let key = RecordKey::parse("rpc").unwrap();
    w.put_secret(key, Secret::from_bytes(b"sec"), T0 + 2)
        .unwrap();

    let full = vec![0x5Cu8; MAX_SNAPSHOT_BYTES];
    w.save_snapshot(&full, T0 + 3).unwrap();
    assert!((fs::metadata(wdir.join(STATE)).unwrap().len() as usize) <= MAX_SEALED_FILE_BYTES);
    let over = vec![0x5Du8; MAX_SNAPSHOT_BYTES + 1];
    assert_eq!(
        w.save_snapshot(&over, T0 + 4),
        Err(StorageError::Format(FormatError::LimitExceeded))
    );
    assert_eq!(w.snapshot().map(<[u8]>::len), Some(MAX_SNAPSHOT_BYTES));
    drop(w);

    let reopened = open_with_keychain(&wdir, &mut kc, MissingFloor::Refuse).unwrap();
    assert_eq!(reopened.snapshot(), Some(full.as_slice()));
    assert_eq!(reopened.pins().get(&target), Some(&pin));
}
