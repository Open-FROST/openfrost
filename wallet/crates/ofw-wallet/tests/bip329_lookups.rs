//! These tests check that lookups accept every spelling that writes accept, and that a label
//! store keeps the one network it was created for.

#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::bip32::Xpub;
use ofw_wallet::{Bip329Type, LabelStore, WalletError, WalletNetwork};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const SIGNET_TR_ADDR: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const ORIGIN: &str = "wpkh([d34db33f/84'/0'/0'])";
const NET: WalletNetwork = WalletNetwork::Main;

/// Returns one reference of each type in a spelling that differs from its canonical form.
fn noncanonical_references() -> Vec<(Bip329Type, String)> {
    let pubkey = Xpub::from_str(MAIN_XPUB).unwrap().public_key.to_string();
    vec![
        (Bip329Type::Tx, TXID.to_ascii_uppercase()),
        (Bip329Type::Addr, MAIN_ADDR.to_ascii_uppercase()),
        (Bip329Type::Pubkey, pubkey.to_ascii_uppercase()),
        (Bip329Type::Input, format!("{TXID}:007")),
        (
            Bip329Type::Output,
            format!("{}:01", TXID.to_ascii_uppercase()),
        ),
    ]
}

#[test]
fn lookups_find_labels_under_every_spelling_that_writes_accept() {
    let mut store = LabelStore::new(NET);
    for (record_type, reference) in noncanonical_references() {
        store
            .set_label(record_type, &reference, Some(ORIGIN), "Mine")
            .unwrap();
        let other_spelling = "wpkh([D34DB33F/84h/0h/00h])";
        assert_eq!(
            store.label_for(record_type, &reference, Some(other_spelling)),
            Some("Mine"),
            "{record_type:?}"
        );
        assert!(store.get(record_type, &reference, Some(ORIGIN)).is_some());
        assert!(store.get(record_type, &reference, None).is_none());
    }
}

#[test]
fn a_store_refuses_references_of_another_network() {
    let mut store = LabelStore::new(NET);
    store
        .set_label(Bip329Type::Addr, MAIN_ADDR, None, "a")
        .unwrap();
    assert_eq!(
        store.set_label(Bip329Type::Addr, SIGNET_TR_ADDR, None, "b"),
        Err(WalletError::WrongNetwork)
    );
    let line = format!(r#"{{"type":"addr","ref":"{SIGNET_TR_ADDR}","label":"b"}}"#);
    assert_eq!(store.import_jsonl(&line), Err(WalletError::WrongNetwork));
    assert_eq!(
        store.label_for(Bip329Type::Addr, SIGNET_TR_ADDR, None),
        None
    );
    let mut again = LabelStore::new(store.network());
    assert_eq!(again.import_jsonl(&store.export_jsonl()), Ok(1));
    assert_eq!(again, store);
}

#[test]
fn stores_of_different_networks_are_not_equal() {
    let line = format!(r#"{{"type":"tx","ref":"{TXID}","label":"Salary"}}"#);
    let mut main = LabelStore::new(NET);
    let mut signet = LabelStore::new(WalletNetwork::Signet);
    main.import_jsonl(&line).unwrap();
    signet.import_jsonl(&line).unwrap();
    assert_eq!(main.export_jsonl(), signet.export_jsonl());
    assert_ne!(main, signet);
}
