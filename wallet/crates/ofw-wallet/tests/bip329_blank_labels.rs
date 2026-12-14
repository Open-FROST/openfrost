//! These tests check that an imported blank label clears the record as `set_label` does, while
//! an omitted label keeps the stored label.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip329Type, LabelStore, WalletCard, WalletDescriptor,
    WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const ACCOUNT_A: &str = "wpkh([11111111/84'/0'/0'])";
const NET: WalletNetwork = WalletNetwork::Main;

/// Returns one JSON line. `label_json` is the JSON string body of the label, and `None` leaves
/// out the label member.
fn tx_line(origin: Option<&str>, label_json: Option<&str>) -> String {
    let origin = origin.map_or(String::new(), |o| format!(r#","origin":"{o}""#));
    let label = label_json.map_or(String::new(), |l| format!(r#","label":"{l}""#));
    format!(r#"{{"type":"tx","ref":"{TXID}"{origin}{label}}}"#)
}

fn labeled_lines() -> Vec<String> {
    vec![
        tx_line(None, Some("Shared")),
        tx_line(Some(ACCOUNT_A), Some("Rent")),
        tx_line(Some(ACCOUNT_A), Some(r"\t\r\n")),
    ]
}

fn cleared_by_set_label() -> LabelStore {
    let mut store = LabelStore::new(NET);
    for (origin, label) in [
        (None, "Shared"),
        (Some(ACCOUNT_A), "Rent"),
        (Some(ACCOUNT_A), "\t"),
    ] {
        store
            .set_label(Bip329Type::Tx, TXID, origin, label)
            .unwrap();
    }
    store
}

fn assert_cleared(store: &LabelStore) {
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)), None);
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), None);
    assert!(store.recent_labels(Some(ACCOUNT_A)).is_empty());
    assert!(!store.export_jsonl().contains("label"));
    assert_eq!(store, &cleared_by_set_label());
    assert_eq!(store.export_jsonl(), cleared_by_set_label().export_jsonl());
}

#[test]
fn an_imported_blank_label_clears_like_set_label() {
    let mut one_batch = LabelStore::new(NET);
    one_batch.import_jsonl(&labeled_lines().join("\n")).unwrap();
    assert_cleared(&one_batch);
    let mut line_by_line = LabelStore::new(NET);
    for line in labeled_lines() {
        line_by_line.import_jsonl(&line).unwrap();
    }
    assert_cleared(&line_by_line);
}

#[test]
fn a_blank_label_for_a_missing_record_creates_nothing() {
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&tx_line(None, Some(" "))).unwrap();
    assert!(store.is_empty());
}

#[test]
fn an_omitted_label_keeps_the_stored_label() {
    let mut store = LabelStore::new(NET);
    store
        .import_jsonl(&tx_line(Some(ACCOUNT_A), Some("Rent")))
        .unwrap();
    store.import_jsonl(&tx_line(Some(ACCOUNT_A), None)).unwrap();
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)),
        Some("Rent")
    );
}

#[test]
fn a_blank_card_label_clears_like_set_label() {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let card = WalletCard {
        version: WALLET_CARD_VERSION,
        name: "Family".into(),
        network: NET,
        threshold: None,
        descriptor: WalletDescriptor::parse(&attach_descriptor_checksum(&body).unwrap(), NET)
            .unwrap(),
        birthday_height: 840_000,
        signers: Vec::new(),
        labels: Some(LabelStore::new(NET)),
    };
    let labels = format!(r#""labels":[{}]"#, labeled_lines().join(","));
    let json = card.to_json().unwrap().replace(r#""labels":[]"#, &labels);
    let parsed = WalletCard::parse_json(&json, NET).unwrap();
    assert_cleared(&parsed.labels.unwrap());
}
