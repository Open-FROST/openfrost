//! These tests check that recent-label suggestions follow the origin rules of `label_for`.

#![forbid(unsafe_code)]

use ofw_wallet::{Bip329Type, LabelStore, WalletNetwork};

const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const ACCOUNT_A: &str = "wpkh([11111111/84'/0'/0'])";
const ACCOUNT_B: &str = "wpkh([22222222/84'/0'/0'])";
const NET: WalletNetwork = WalletNetwork::Main;

fn line(index: u64, origin: Option<&str>, label: &str) -> String {
    let origin = origin.map_or(String::new(), |o| format!(r#","origin":"{o}""#));
    format!(r#"{{"type":"tx","ref":"{index:064x}"{origin},"label":"{label}"}}"#)
}

#[test]
fn suggestions_offer_own_and_shared_labels_only() {
    let mut store = LabelStore::new(NET);
    let lines = [
        line(1, Some(ACCOUNT_A), "Rent"),
        line(2, Some(ACCOUNT_B), "Salary"),
        line(3, None, "Shared"),
    ];
    store.import_jsonl(&lines.join("\n")).unwrap();
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_B), "Groceries")
        .unwrap();
    assert_eq!(store.recent_labels(Some(ACCOUNT_A)), ["Shared", "Rent"]);
    let spelled = "wpkh([22222222/84h/0h/0h])";
    assert_eq!(
        store.recent_labels(Some(spelled)),
        ["Groceries", "Shared", "Salary"]
    );
    assert_eq!(store.recent_labels(None), ["Shared"]);
    assert_eq!(store.recent_labels(Some("not an origin")), ["Shared"]);
    let bad_origin = Some("not an origin");
    let shared_ref = format!("{:064x}", 3);
    assert_eq!(
        store.label_for(Bip329Type::Tx, &shared_ref, bad_origin),
        Some("Shared")
    );
    let own_ref = format!("{:064x}", 1);
    assert_eq!(store.label_for(Bip329Type::Tx, &own_ref, bad_origin), None);
}

#[test]
fn suggestions_are_distinct_newest_first_and_capped() {
    let mut store = LabelStore::new(NET);
    let lines: Vec<String> = (1..=100)
        .map(|i| line(i, Some(ACCOUNT_A), &format!("Label{}", i % 40)))
        .collect();
    store.import_jsonl(&lines.join("\n")).unwrap();
    let other: Vec<String> = (101..=150)
        .map(|i| line(i, Some(ACCOUNT_B), &format!("Other{i}")))
        .collect();
    store.import_jsonl(&other.join("\n")).unwrap();
    let suggested = store.recent_labels(Some(ACCOUNT_A));
    assert_eq!(suggested.len(), 32);
    assert_eq!(suggested[..3], ["Label20", "Label19", "Label18"]);
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_A), "Label5")
        .unwrap();
    assert_eq!(
        store.recent_labels(Some(ACCOUNT_A))[..2],
        ["Label5", "Label20"]
    );
}

#[test]
fn a_noisy_account_never_evicts_another_accounts_suggestions() {
    let mut store = LabelStore::new(NET);
    let own: Vec<String> = (1..=40)
        .map(|i| line(i, Some(ACCOUNT_A), &format!("Label{i}")))
        .collect();
    store.import_jsonl(&own.join("\n")).unwrap();
    let noisy: Vec<String> = (101..=400)
        .map(|i| line(i, Some(ACCOUNT_B), &format!("Other{i}")))
        .collect();
    store.import_jsonl(&noisy.join("\n")).unwrap();
    let suggested = store.recent_labels(Some(ACCOUNT_A));
    assert_eq!(suggested.len(), 32);
    assert_eq!(suggested[..2], ["Label40", "Label39"]);
}

#[test]
fn one_import_keeps_suggestions_for_each_account() {
    let mut lines: Vec<String> = (1..=10)
        .map(|i| line(i, Some(ACCOUNT_A), &format!("A{i}")))
        .collect();
    lines.extend((11..=140).map(|i| line(i, Some(ACCOUNT_B), &format!("B{i}"))));
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&lines.join("\n")).unwrap();
    let suggested = store.recent_labels(Some(ACCOUNT_A));
    assert_eq!(suggested.len(), 10);
    assert_eq!(suggested[0], "A10");
}

#[test]
fn suggestions_follow_the_labels_that_records_hold_now() {
    let mut store = LabelStore::new(NET);
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_A), "Draft")
        .unwrap();
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_A), "Final")
        .unwrap();
    assert_eq!(store.recent_labels(Some(ACCOUNT_A)), ["Final"]);
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_A), " ")
        .unwrap();
    assert!(store.recent_labels(Some(ACCOUNT_A)).is_empty());
}
