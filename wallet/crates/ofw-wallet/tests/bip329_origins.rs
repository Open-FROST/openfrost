//! These tests check that BIP-329 origins are abbreviated descriptors with only key origins, kept in
//! one canonical spelling.

#![forbid(unsafe_code)]

use ofw_wallet::{Bip329Type, LabelStore, WalletError, WalletNetwork};

const NET: WalletNetwork = WalletNetwork::Main;
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";

fn tx_line(origin: &str, label: &str) -> String {
    format!(r#"{{"type":"tx","ref":"{TXID}","origin":"{origin}","label":"{label}"}}"#)
}

#[test]
fn origins_follow_the_abbreviated_descriptor_grammar() {
    for bad in [
        "Savings",
        "tr()",
        "tr([1111111/86'])",
        "tr([11111111/86H])",
        "tr([11111111/2147483648])",
        "tr([11111111/86'])x",
        "wpkh([11111111/84'/0'/0']",
        "wsh(wpkh([11111111]))",
        "sh(tr([11111111]))",
        "multi(0,[11111111])",
        "multi(3,[11111111],[22222222])",
    ] {
        let mut store = LabelStore::new(NET);
        let res = store.import_jsonl(&tx_line(bad, "x"));
        assert_eq!(res, Err(WalletError::InvalidLabelRecord), "{bad}");
    }
}

#[test]
fn origin_spellings_normalize_to_one_record() {
    let jsonl = [
        tx_line("wpkh([D34DB33F/84h/0'/00h])", "A"),
        tx_line("wpkh([d34db33f/84'/0h/0'])", "B"),
        tx_line(
            "sh(wsh(sortedmulti(2,[11111111/48h/0h/0h/1h],[22222222/48'/0'/0'/1'])))",
            "C",
        ),
    ]
    .join("\n");
    let mut store = LabelStore::new(NET);
    assert_eq!(store.import_jsonl(&jsonl), Ok(3));
    let origins: Vec<_> = store.records().filter_map(|r| r.origin.clone()).collect();
    assert_eq!(
        origins,
        [
            "sh(wsh(sortedmulti(2,[11111111/48'/0'/0'/1'],[22222222/48'/0'/0'/1'])))",
            "wpkh([d34db33f/84'/0'/0'])",
        ]
    );
}

#[test]
fn canonical_origins_of_each_supported_form_round_trip_unchanged() {
    for origin in [
        "tr([11111111])",
        "pkh([11111111/44'/0'/0'])",
        "sh(wpkh([11111111/49'/0'/0']))",
        "wsh(pkh([11111111/0/7]))",
        "multi(1,[11111111])",
        "wsh(multi(2,[11111111/48'/0'/0'/2'],[22222222/48'/0'/0'/2']))",
    ] {
        let mut store = LabelStore::new(NET);
        store.import_jsonl(&tx_line(origin, "x")).unwrap();
        let stored = store.records().next().unwrap().origin.clone();
        assert_eq!(stored.as_deref(), Some(origin));
    }
}

/// Returns a multisig origin with `keys` key origins inside the wrappers of `shape`.
fn multisig_origin(shape: &str, keys: usize) -> String {
    let origins: Vec<String> = (1..=keys).map(|i| format!("[{i:08x}]")).collect();
    shape.replace("KEYS", &format!("1,{}", origins.join(",")))
}

#[test]
fn multisig_origins_follow_the_key_limit_of_their_wrapper() {
    for (shape, max_keys) in [
        ("multi(KEYS)", 3),
        ("sortedmulti(KEYS)", 3),
        ("sh(multi(KEYS))", 15),
        ("sh(sortedmulti(KEYS))", 15),
        ("wsh(multi(KEYS))", 20),
        ("sh(wsh(sortedmulti(KEYS)))", 20),
    ] {
        let fits = tx_line(&multisig_origin(shape, max_keys), "x");
        assert_eq!(LabelStore::new(NET).import_jsonl(&fits), Ok(1), "{shape}");
        let over = tx_line(&multisig_origin(shape, max_keys + 1), "x");
        let res = LabelStore::new(NET).import_jsonl(&over);
        assert_eq!(res, Err(WalletError::InvalidLabelRecord), "{shape}");
    }
}

#[test]
fn sortedmulti_origins_match_in_any_key_order_and_multi_keeps_its_order() {
    let sorted = "wsh(sortedmulti(2,[11111111/48'/0'/0'/2'],[22222222/48'/0'/0'/2']))";
    let reversed = "wsh(sortedmulti(2,[22222222/48h/0h/0h/2h],[11111111/48'/0'/0'/2']))";
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&tx_line(reversed, "Vault")).unwrap();
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(sorted)),
        Some("Vault")
    );
    store.import_jsonl(&tx_line(sorted, "Vault two")).unwrap();
    assert_eq!(store.len(), 1);
    assert_eq!(
        store.label_for(Bip329Type::Tx, TXID, Some(reversed)),
        Some("Vault two")
    );
    assert!(store.export_jsonl().contains(sorted));
    let multi = |origin: &str| origin.replace("sortedmulti", "multi");
    let mut ordered = LabelStore::new(NET);
    ordered
        .import_jsonl(&tx_line(&multi(reversed), "Ordered"))
        .unwrap();
    let lookup = ordered.label_for(Bip329Type::Tx, TXID, Some(&multi(sorted)));
    assert_eq!(lookup, None);
}
