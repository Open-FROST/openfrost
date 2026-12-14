//! These tests check BIP-329 label parsing, the label store, and its caps and refusals.

#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::bip32::Xpub;
use bitcoin::hashes::Hash;
use bitcoin::{OutPoint, Txid};
use ofw_codec::hex;
use ofw_wallet::{
    Bip329Record, Bip329Type, LabelStore, WalletError, WalletNetwork, MAX_BIP329_BYTES,
    MAX_LABEL_BYTES,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const SIGNET_TR_ADDR: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
const SAMPLE_TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;

fn six_type_jsonl() -> String {
    let pubkey_hex = Xpub::from_str(MAIN_XPUB).unwrap().public_key.to_string();
    [
        format!(r#"{{"type":"tx","ref":"{SAMPLE_TXID}","label":"Salary"}}"#),
        format!(r#"{{"type":"addr","ref":"{MAIN_ADDR}","label":"Payroll"}}"#),
        format!(r#"{{"type":"pubkey","ref":"{pubkey_hex}","label":"KeyA"}}"#),
        format!(r#"{{"type":"input","ref":"{SAMPLE_TXID}:0","label":"OldInput"}}"#),
        format!(
            r#"{{"type":"output","ref":"{SAMPLE_TXID}:1","label":"ColdCoin","spendable":false}}"#
        ),
        format!(r#"{{"type":"xpub","ref":"{MAIN_XPUB}","label":"Account0"}}"#),
    ]
    .join("\n")
}

#[test]
fn bip329_all_six_types_round_trip_and_sync_freeze() {
    let op = OutPoint::new(Txid::from_str(SAMPLE_TXID).unwrap(), 1);
    let op_str = op.to_string();
    let mut store = LabelStore::new();
    assert_eq!(store.import_jsonl(&six_type_jsonl(), NET).unwrap(), 6);
    assert_eq!(store.len(), 6);
    assert!(store.is_output_frozen(op) && store.frozen_outpoints().contains(&op));
    assert_eq!(
        store.label_for(Bip329Type::Output, &op_str, None),
        Some("ColdCoin")
    );
    let exported = store.export_jsonl();
    let mut restored = LabelStore::new();
    assert_eq!(restored.import_jsonl(&exported, NET).unwrap(), 6);
    assert_eq!(restored.export_jsonl(), exported);
    store.set_output_spendable(op, true).unwrap();
    assert!(!store.is_output_frozen(op));
    assert_eq!(
        store.label_for(Bip329Type::Output, &op_str, None),
        Some("ColdCoin")
    );
}

#[test]
fn bip329_enforces_label_cap_and_atomic_network_rejection() {
    let mut store = LabelStore::new();
    let exact = "a".repeat(MAX_LABEL_BYTES);
    let over = "a".repeat(MAX_LABEL_BYTES + 1);
    store
        .set_label(Bip329Type::Tx, SAMPLE_TXID, None, &exact, NET)
        .unwrap();
    assert_eq!(
        store.set_label(Bip329Type::Tx, SAMPLE_TXID, None, &over, NET),
        Err(WalletError::LabelTooLarge)
    );
    let mut clean = LabelStore::new();
    let mixed = format!(
        "{{\"type\":\"tx\",\"ref\":\"{SAMPLE_TXID}\",\"label\":\"Ok\"}}\n\
         {{\"type\":\"addr\",\"ref\":\"{SIGNET_TR_ADDR}\",\"label\":\"Wrong\"}}"
    );
    assert_eq!(
        clean.import_jsonl(&mixed, NET),
        Err(WalletError::WrongNetwork)
    );
    assert!(clean.is_empty());
}

#[test]
fn bip329_import_refuses_document_over_sixteen_mib() {
    let mut store = LabelStore::new();
    let huge = "\n".repeat(MAX_BIP329_BYTES + 1);
    assert_eq!(
        store.import_jsonl(&huge, NET),
        Err(WalletError::InvalidLabelRecord)
    );
}

#[test]
fn bip329_label_and_spendable_sync_across_origins_and_fast_fail_huge_xpub() {
    let mut store = LabelStore::new();
    let op = OutPoint::new(Txid::from_str(SAMPLE_TXID).unwrap(), 0);
    let orig_line = format!(
        r#"{{"type":"output","ref":"{op}","origin":"tr([11111111/86h/0h/0h])","label":"Old","spendable":false}}"#
    );
    store.import_jsonl(&orig_line, NET).unwrap();
    let origin = Some("tr([11111111/86h/0h/0h])");
    store
        .set_label(Bip329Type::Output, op.to_string(), origin, "", NET)
        .unwrap();
    assert_eq!(
        store.label_for(Bip329Type::Output, &op.to_string(), origin),
        None
    );
    let unfreeze = format!(r#"{{"type":"output","ref":"{op}","spendable":true}}"#);
    store.import_jsonl(&unfreeze, NET).unwrap();
    assert!(!store.is_output_frozen(op) && !store.frozen_outpoints().contains(&op));
    let huge_xpub = format!(r#"{{"type":"xpub","ref":"{}"}}"#, "1".repeat(200_000));
    assert_eq!(
        store.import_jsonl(&huge_xpub, NET),
        Err(WalletError::InvalidLabelRecord)
    );
}

#[test]
fn bip329_unfreeze_propagates_and_distinct_origins_stay_separate() {
    let op = OutPoint::new(Txid::from_str(SAMPLE_TXID).unwrap(), 0);
    let (mut store_a, mut store_b) = (LabelStore::new(), LabelStore::new());
    store_a.set_output_spendable(op, false).unwrap();
    store_b.set_output_spendable(op, false).unwrap();
    store_a.set_output_spendable(op, true).unwrap();
    let exported = store_a.export_jsonl();
    assert!(exported.contains("\"spendable\":true"));
    store_b.import_jsonl(&exported, NET).unwrap();
    assert!(!store_b.is_output_frozen(op));
    let multi_origin = format!(
        "{{\"type\":\"tx\",\"ref\":\"{SAMPLE_TXID}\",\"origin\":\"wpkh([11111111/84h/0h/0h])\",\"label\":\"AcctA\"}}\n\
         {{\"type\":\"tx\",\"ref\":\"{SAMPLE_TXID}\",\"origin\":\"tr([22222222/86h/0h/0h])\",\"label\":\"AcctB\"}}"
    );
    let mut tx_store = LabelStore::new();
    assert_eq!(tx_store.import_jsonl(&multi_origin, NET), Ok(2));
    let mut round = LabelStore::new();
    assert_eq!(round.import_jsonl(&tx_store.export_jsonl(), NET), Ok(2));
    assert_eq!(round, tx_store);
}

#[test]
fn bip329_uncompressed_pubkey_and_unknown_type_skip() {
    let pk = Xpub::from_str(MAIN_XPUB).unwrap().public_key;
    let comp = hex::encode(&pk.serialize());
    let uncomp = hex::encode(&pk.serialize_uncompressed());
    let jsonl = format!(
        "{{\"type\":\"spscan\",\"ref\":\"future_ref\",\"label\":\"Ignored\"}}\n\
         {{\"type\":\"pubkey\",\"ref\":\"{}\",\"label\":\"Comp\"}}\n\
         {{\"type\":\"pubkey\",\"ref\":\"{}\",\"label\":\"Uncomp\"}}",
        comp.to_ascii_uppercase(),
        uncomp.to_ascii_uppercase()
    );
    let mut store = LabelStore::new();
    assert_eq!(store.import_jsonl(&jsonl, NET), Ok(2));
    assert_eq!(
        store.label_for(Bip329Type::Pubkey, &comp, None),
        Some("Comp")
    );
    assert_eq!(
        store.label_for(Bip329Type::Pubkey, &uncomp, None),
        Some("Uncomp")
    );
}

#[test]
fn label_store_equality_ignores_insert_order() {
    let (mut s1, mut s2) = (LabelStore::new(), LabelStore::new());
    let tx2 = Txid::from_byte_array([0x22; 32]).to_string();
    s1.set_label(Bip329Type::Tx, SAMPLE_TXID, None, "First", NET)
        .unwrap();
    s1.set_label(Bip329Type::Tx, &tx2, None, "Second", NET)
        .unwrap();
    s2.set_label(Bip329Type::Tx, &tx2, None, "Second", NET)
        .unwrap();
    s2.set_label(Bip329Type::Tx, SAMPLE_TXID, None, "First", NET)
        .unwrap();
    assert_eq!(s1, s2);
}

#[test]
fn bip329_debug_omits_references_labels_and_origins() {
    let rec = Bip329Record {
        record_type: Bip329Type::Addr,
        reference: MAIN_ADDR.into(),
        label: Some("SecretVaultLabel".into()),
        origin: Some("73c5da0a".into()),
        spendable: None,
    };
    let mut store = LabelStore::new();
    store
        .set_label(Bip329Type::Addr, MAIN_ADDR, None, "SecretVaultLabel", NET)
        .unwrap();
    let blob = format!("{rec:?} {store:?}");
    for secret in [MAIN_ADDR, "SecretVaultLabel", "73c5da0a"] {
        assert!(!blob.contains(secret), "Debug leaked {secret}");
    }
}

fn assert_export_is_a_fixed_point(jsonl: &str) {
    let mut store = LabelStore::new();
    store.import_jsonl(jsonl, NET).unwrap();
    let first = store.export_jsonl();
    let mut again = LabelStore::new();
    again.import_jsonl(&first, NET).unwrap();
    assert_eq!(again.export_jsonl(), first);
}

#[test]
fn records_joining_a_frozen_outpoint_inherit_the_freeze() {
    let op = format!("{SAMPLE_TXID}:0");
    let frozen = format!(
        r#"{{"type":"output","ref":"{op}","origin":"tr([11111111/86'/0'/0'])","spendable":false}}"#
    );
    let plain = format!(r#"{{"type":"output","ref":"{op}","label":"Cold"}}"#);
    let other = format!(
        r#"{{"type":"output","ref":"{op}","origin":"tr([22222222/86'/0'/0'])","label":"B"}}"#
    );
    assert_export_is_a_fixed_point(&format!("{frozen}\n{plain}"));
    assert_export_is_a_fixed_point(&format!("{plain}\n{frozen}\n{other}"));
    let mut store = LabelStore::new();
    store
        .import_jsonl(&format!("{frozen}\n{plain}"), NET)
        .unwrap();
    assert!(store.records().all(|rec| rec.spendable == Some(false)));
}
