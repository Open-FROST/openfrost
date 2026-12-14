//! These tests check that label lookups pick the asking wallet's origin and never another account's.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip329Type, LabelStore, WalletDescriptor, WalletNetwork,
};

const NET: WalletNetwork = WalletNetwork::Main;
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const ACCOUNT_A: &str = "wpkh([11111111/84'/0'/0'])";
const ACCOUNT_B: &str = "tr([73c5da0a/86'/0'/0'])";

fn tx_line(origin: Option<&str>, label: &str) -> String {
    let origin = origin.map_or(String::new(), |o| format!(r#","origin":"{o}""#));
    format!(r#"{{"type":"tx","ref":"{TXID}"{origin},"label":"{label}"}}"#)
}

fn store_of(lines: &[String]) -> LabelStore {
    let mut store = LabelStore::new();
    store.import_jsonl(&lines.join("\n"), NET).unwrap();
    store
}

#[test]
fn a_label_of_another_account_is_not_returned() {
    let store = store_of(&[tx_line(Some(ACCOUNT_A), "AcctA")]);
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_B)), None);
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), None);
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)),
        Some("AcctA")
    );
}

#[test]
fn each_account_sees_its_own_label_before_the_shared_one() {
    let store = store_of(&[
        tx_line(Some(ACCOUNT_A), "AcctA"),
        tx_line(Some(ACCOUNT_B), "AcctB"),
        tx_line(None, "Shared"),
    ]);
    let hardened_h = "tr([73C5DA0A/86h/0h/0h])";
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)),
        Some("AcctA")
    );
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(hardened_h)),
        Some("AcctB")
    );
    let other = "wpkh([22222222/84'/0'/1'])";
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(other)),
        Some("Shared")
    );
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), Some("Shared"));
    let record = store.get(Bip329Type::Tx, TXID, Some(hardened_h)).unwrap();
    assert_eq!(record.origin.as_deref(), Some(ACCOUNT_B));
}

#[test]
fn a_descriptor_names_its_own_abbreviated_origin() {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let desc = WalletDescriptor::parse(&attach_descriptor_checksum(&body).unwrap(), NET).unwrap();
    let origin = desc.abbreviated_origin();
    assert_eq!(origin.as_deref(), Some(ACCOUNT_B));
    let store = store_of(&[
        tx_line(Some(ACCOUNT_A), "AcctA"),
        tx_line(Some(ACCOUNT_B), "AcctB"),
    ]);
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, origin.as_deref()),
        Some("AcctB")
    );
    let bare = attach_descriptor_checksum(&format!("tr({MAIN_XPUB}/0/*)")).unwrap();
    assert_eq!(
        WalletDescriptor::parse(&bare, NET)
            .unwrap()
            .abbreviated_origin(),
        None
    );
}

#[test]
fn an_edit_in_one_account_leaves_the_other_account_alone() {
    let mut store = store_of(&[tx_line(Some(ACCOUNT_A), "AcctA")]);
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_B), "Mine", NET)
        .unwrap();
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)),
        Some("AcctA")
    );
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_B)),
        Some("Mine")
    );
    let stored = store.get(Bip329Type::Tx, TXID, Some(ACCOUNT_B)).unwrap();
    assert_eq!(stored.origin.as_deref(), Some(ACCOUNT_B));
}

#[test]
fn clearing_a_label_also_clears_the_shared_fallback() {
    let mut store = store_of(&[tx_line(Some(ACCOUNT_A), "AcctA"), tx_line(None, "Shared")]);
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_B), "Mine", NET)
        .unwrap();
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), Some("Shared"));
    store
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_B), " ", NET)
        .unwrap();
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_B)), None);
    assert_eq!(store.label_for(Bip329Type::Tx, TXID, None), None);
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(ACCOUNT_A)),
        Some("AcctA")
    );
}

#[test]
fn a_new_account_record_takes_the_outpoint_freeze() {
    let outpoint = format!("{TXID}:0");
    let frozen = format!(
        r#"{{"type":"output","ref":"{outpoint}","origin":"{ACCOUNT_A}","label":"A","spendable":false}}"#
    );
    let mut store = store_of(&[frozen]);
    store
        .set_label(Bip329Type::Output, &outpoint, Some(ACCOUNT_B), "B", NET)
        .unwrap();
    let record = store
        .get(Bip329Type::Output, &outpoint, Some(ACCOUNT_B))
        .unwrap();
    assert_eq!(record.spendable, Some(false));
    let export = store.export_jsonl();
    let mut again = LabelStore::new();
    again.import_jsonl(&export, NET).unwrap();
    assert_eq!(again.export_jsonl(), export);
}
