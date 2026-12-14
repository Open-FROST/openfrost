//! These tests check the store's record cap and that its byte count equals its JSON Lines export.

use bitcoin::hashes::Hash;
use bitcoin::{OutPoint, Txid};

use super::LabelStore;
use crate::bip329::{
    record_bytes, record_to_value, Bip329Record, Bip329Type, MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::{WalletError, WalletNetwork};

const PADDED_LABEL_BYTES: usize = 60_000;
const SPENDABLE_FLAG_BYTES: usize = r#","spendable":false"#.len();

fn outpoint() -> OutPoint {
    OutPoint::new(Txid::from_byte_array([7; 32]), 1)
}

fn output_record(account: u32, label: &str) -> Bip329Record {
    Bip329Record {
        record_type: Bip329Type::Output,
        reference: outpoint().to_string(),
        label: (!label.is_empty()).then(|| label.to_owned()),
        origin: Some(format!("tr([{account:08x}/86'/0'/0'])")),
        spendable: None,
    }
}

fn exported_bytes(store: &LabelStore) -> usize {
    store
        .records()
        .map(|rec| record_to_value(rec).to_string().len() + 1)
        .sum()
}

#[test]
fn byte_count_matches_the_escaped_export_after_import_and_freeze_sync() {
    let mut store = LabelStore::new();
    let op = outpoint();
    let ctrl = "\\u0001".repeat(40);
    let jsonl = format!(
        "{{\"type\":\"output\",\"ref\":\"{op}\",\"origin\":\"tr([00000001/86'/0'/0'])\",\"label\":\"{ctrl}\"}}\n\
         {{\"type\":\"output\",\"ref\":\"{op}\",\"origin\":\"tr([00000002/86'/0'/0'])\",\"label\":\"q\\\"q\"}}\n\
         {{\"type\":\"output\",\"ref\":\"{op}\",\"spendable\":false}}"
    );
    store.import_jsonl(&jsonl, WalletNetwork::Main).unwrap();
    assert_eq!(store.total_bytes, exported_bytes(&store));
    store.set_output_spendable(op, true).unwrap();
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

/// Fills the store until fewer bytes remain than one freeze flag needs.
fn store_without_room_for_a_flag() -> LabelStore {
    let mut store = LabelStore::new();
    let big = "a".repeat(PADDED_LABEL_BYTES);
    let mut account = 0;
    while store.total_bytes + record_bytes(&output_record(account, &big)) <= MAX_STORE_BYTES {
        store.upsert_record(output_record(account, &big)).unwrap();
        account += 1;
    }
    let room = MAX_STORE_BYTES - store.total_bytes;
    let pad = room + 1 - record_bytes(&output_record(account, "a")) - SPENDABLE_FLAG_BYTES / 2;
    store
        .upsert_record(output_record(account, &"a".repeat(pad)))
        .unwrap();
    assert!(MAX_STORE_BYTES - store.total_bytes < SPENDABLE_FLAG_BYTES);
    store
}

#[test]
fn freeze_sync_past_the_byte_cap_fails_and_changes_nothing() {
    let mut store = store_without_room_for_a_flag();
    let before = (store.clone(), store.total_bytes);
    let res = store.set_output_spendable(outpoint(), false);
    assert_eq!(res, Err(WalletError::LabelTooLarge));
    assert_eq!((store.clone(), store.total_bytes), before);
}

fn fill_to_record_cap() -> LabelStore {
    let mut store = LabelStore::new();
    for i in 0..MAX_BIP329_RECORDS {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
        store
            .upsert_record(Bip329Record {
                record_type: Bip329Type::Tx,
                reference: Txid::from_byte_array(bytes).to_string(),
                label: Some("x".into()),
                origin: None,
                spendable: None,
            })
            .unwrap();
    }
    store
}

#[test]
fn cumulative_record_cap_blocks_excess_sets_and_imports() {
    let mut store = fill_to_record_cap();
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
    let extra = Txid::from_byte_array([0xff; 32]);
    let net = WalletNetwork::Main;
    let set = store.set_label(Bip329Type::Tx, extra.to_string(), None, "over", net);
    assert_eq!(set, Err(WalletError::InvalidLabelRecord));
    let freeze = store.set_output_spendable(OutPoint::new(extra, 0), false);
    assert_eq!(freeze, Err(WalletError::InvalidLabelRecord));
    let line = format!(r#"{{"type":"tx","ref":"{extra}","label":"over"}}"#);
    assert_eq!(
        store.import_jsonl(&line, net),
        Err(WalletError::InvalidLabelRecord)
    );
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
}
