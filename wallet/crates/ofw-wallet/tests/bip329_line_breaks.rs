//! These tests check that tabs, carriage returns, and line feeds in a label fold to one space,
//! while every other hidden control still fails.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip329Type, LabelStore, WalletCard, WalletDescriptor, WalletError,
    WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;

/// Returns one JSON line whose label is the JSON string body `label_json`.
fn tx_line(label_json: &str) -> String {
    format!(r#"{{"type":"tx","ref":"{TXID}","label":"{label_json}"}}"#)
}

fn imported_label(label_json: &str) -> Option<String> {
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&tx_line(label_json)).unwrap();
    store
        .label_for(Bip329Type::Tx, TXID, None)
        .map(str::to_owned)
}

#[test]
fn imported_line_breaks_fold_to_one_space_and_the_export_is_stable() {
    assert_eq!(imported_label(r"a\tb\nc").as_deref(), Some("a b c"));
    assert_eq!(imported_label(r"x\r\n\t\ny").as_deref(), Some("x y"));
    assert_eq!(
        imported_label(r" two  spaces ").as_deref(),
        Some(" two  spaces ")
    );
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&tx_line(r"a\tb\nc")).unwrap();
    let export = store.export_jsonl();
    assert_eq!(export, tx_line("a b c"));
    let mut again = LabelStore::new(NET);
    again.import_jsonl(&export).unwrap();
    assert_eq!(again.export_jsonl(), export);
}

#[test]
fn set_label_folds_line_breaks_and_a_blank_result_clears() {
    let mut store = LabelStore::new(NET);
    store
        .set_label(Bip329Type::Tx, TXID, None, "Rent\r\nJuly")
        .unwrap();
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, None),
        Some("Rent July")
    );
    assert_eq!(store.recent_labels(None), ["Rent July"]);
    store
        .set_label(Bip329Type::Tx, TXID, None, "\t\r\n")
        .unwrap();
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), None);
}

#[test]
fn card_labels_fold_line_breaks() {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let descriptor = attach_descriptor_checksum(&body).unwrap();
    let card = WalletCard {
        version: WALLET_CARD_VERSION,
        name: "Family".into(),
        network: NET,
        threshold: None,
        descriptor: WalletDescriptor::parse(&descriptor, NET).unwrap(),
        birthday_height: 840_000,
        signers: Vec::new(),
        labels: Some(LabelStore::new(NET)),
    };
    let json = card.to_json().unwrap().replace(
        r#""labels":[]"#,
        &format!(r#""labels":[{}]"#, tx_line(r"a\tb\nc")),
    );
    let parsed = WalletCard::parse_json(&json, NET).unwrap();
    let labels = parsed.labels.unwrap();
    assert_eq!(labels.label_for(Bip329Type::Tx, TXID, None), Some("a b c"));
}

#[test]
fn other_hidden_controls_still_fail_next_to_line_breaks() {
    for label_json in ["a\\tb\\u202e", "a\\nb\\u0007", "\\u2066a\\r\\nb"] {
        let mut store = LabelStore::new(NET);
        let res = store.import_jsonl(&tx_line(label_json));
        assert_eq!(res, Err(WalletError::InvalidLabelRecord), "{label_json}");
    }
    let mut store = LabelStore::new(NET);
    let set = store.set_label(Bip329Type::Tx, TXID, None, "a\tb\u{202e}");
    assert_eq!(set, Err(WalletError::InvalidLabelRecord));
    assert!(store.is_empty());
}

#[test]
fn unicode_line_separators_fold_like_line_feeds() {
    for label_json in [
        r"Rent July",
        r"Rent July",
        r"Rent\u0085July",
        r"Rent \r\n July",
    ] {
        assert_eq!(
            imported_label(label_json).as_deref(),
            Some("Rent July"),
            "{label_json}"
        );
    }
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&tx_line(r"Rent July")).unwrap();
    let export = store.export_jsonl();
    assert_eq!(export, tx_line("Rent July"));
    assert!(!export.contains(['\u{2028}', '\u{2029}', '\u{85}']));
    store
        .set_label(Bip329Type::Tx, TXID, None, "a\u{2029}b\u{85}c")
        .unwrap();
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), Some("a b c"));
}
