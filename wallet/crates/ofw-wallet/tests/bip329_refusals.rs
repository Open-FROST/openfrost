//! These tests check that BIP-329 labels and origins refuse secrets and oversized fields.

#![forbid(unsafe_code)]

use ofw_wallet::{
    Bip329Type, LabelStore, WalletError, WalletNetwork, MAX_LABEL_BYTES, MAX_ORIGIN_BYTES,
};

const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const MAIN_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const SAMPLE_TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;

/// BIP-38 test vector without EC multiplication.
const BIP38_KEY: &str = "6PRVWUbkzzsbcVac2qwfssoUJAN1Xhrg6bNk8J7Nzm5H7kxEbn2Nh2ZoGg";

fn addr_line(field: &str, value: &str) -> String {
    format!(r#"{{"type":"addr","ref":"{MAIN_ADDR}","{field}":"{value}"}}"#)
}

#[test]
fn labels_refuse_plain_and_glued_secrets_but_keep_benign_text() {
    let mut store = LabelStore::new(NET);
    let benign = "bc1p5cyxnuxmetprvuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
    store
        .set_label(Bip329Type::Tx, SAMPLE_TXID, None, benign)
        .unwrap();
    for secret in [
        MAIN_XPRV.to_owned(),
        format!("prefix{MAIN_XPRV}suffix"),
        MAIN_WIF.to_owned(),
        format!("k{MAIN_WIF}"),
        format!("{}{MAIN_WIF}", "a".repeat(120)),
        format!("paper backup {BIP38_KEY}"),
    ] {
        let set = store.set_label(Bip329Type::Addr, MAIN_ADDR, None, &secret);
        assert_eq!(set, Err(WalletError::PrivateKeyRefused));
        let import = store.import_jsonl(&addr_line("label", &secret));
        assert_eq!(import, Err(WalletError::PrivateKeyRefused));
    }
    let flood = "K".repeat(60_000);
    store
        .set_label(Bip329Type::Tx, SAMPLE_TXID, None, &flood)
        .unwrap();
}

#[test]
fn origins_refuse_oversize_and_non_delimiter_prefixed_secrets() {
    let mut store = LabelStore::new(NET);
    let long_origin = "a".repeat(MAX_ORIGIN_BYTES + 1);
    let long = store.import_jsonl(&addr_line("origin", &long_origin));
    assert_eq!(long, Err(WalletError::InvalidLabelRecord));
    for origin in [
        format!("[{MAIN_XPRV}]"),
        format!("key:{MAIN_XPRV}"),
        format!("k={MAIN_WIF}"),
    ] {
        let import = store.import_jsonl(&addr_line("origin", &origin));
        assert_eq!(import, Err(WalletError::PrivateKeyRefused), "{origin}");
    }
    assert!(store.is_empty());
}

#[test]
fn escaped_label_at_the_cap_merges_and_round_trips() {
    let mut store = LabelStore::new(NET);
    let quotes = "\\\"".repeat(MAX_LABEL_BYTES);
    let origin = "tr([73c5da0a/86h/0h/0h])";
    let merged = format!(
        "{{\"type\":\"addr\",\"ref\":\"{MAIN_ADDR}\",\"origin\":\"{origin}\",\"label\":\"{quotes}\"}}\n\
         {{\"type\":\"addr\",\"ref\":\"{MAIN_ADDR}\",\"origin\":\"{origin}\"}}"
    );
    assert_eq!(store.import_jsonl(&merged), Ok(2));
    let exported = store.export_jsonl();
    let mut again = LabelStore::new(NET);
    assert_eq!(again.import_jsonl(&exported), Ok(1));
    assert_eq!(again.export_jsonl(), exported);
}

#[test]
fn long_addr_refs_fail_before_address_decoding() {
    for reference in ["1".repeat(500_000), format!("bc1q{}", "q".repeat(500_000))] {
        let line = format!(r#"{{"type":"addr","ref":"{reference}","label":"x"}}"#);
        let res = LabelStore::new(NET).import_jsonl(&line);
        assert_eq!(res, Err(WalletError::InvalidLabelRecord));
    }
}

#[test]
fn labels_past_the_secret_scan_budget_are_a_typed_refusal() {
    let flood = "5H".repeat(300);
    let mut store = LabelStore::new(NET);
    let line = format!(r#"{{"type":"tx","ref":"{SAMPLE_TXID}","label":"{flood}"}}"#);
    assert_eq!(
        store.import_jsonl(&line),
        Err(WalletError::PrivateKeyRefused)
    );
    let set = store.set_label(Bip329Type::Tx, SAMPLE_TXID, None, &flood);
    assert_eq!(set, Err(WalletError::PrivateKeyRefused));
    let within = "5H".repeat(100);
    store
        .set_label(Bip329Type::Tx, SAMPLE_TXID, None, &within)
        .unwrap();
}

/// Texts with a bidi override, C0 controls, a bidi isolate, and a C1 control.
const HIDDEN_TEXTS: [&str; 5] = [
    "pay\u{202e}ment",
    "bell\u{7}",
    "esc\u{1b}ape",
    "iso\u{2066}late",
    "c1\u{85}control",
];

#[test]
fn labels_refuse_hidden_controls_in_every_path() {
    let mut store = LabelStore::new(NET);
    for text in HIDDEN_TEXTS {
        let set = store.set_label(Bip329Type::Tx, SAMPLE_TXID, None, text);
        assert_eq!(set, Err(WalletError::InvalidLabelRecord), "{text:?}");
        let line = format!(
            r#"{{"type":"tx","ref":"{SAMPLE_TXID}","label":"{}"}}"#,
            json_string_body(text)
        );
        assert_eq!(
            store.import_jsonl(&line),
            Err(WalletError::InvalidLabelRecord)
        );
    }
    assert!(store.is_empty());
}

/// Writes `text` as the body of a JSON string with every non-ASCII or control character escaped.
fn json_string_body(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            ' '..='~' => c.to_string(),
            _ => format!("\\u{:04x}", u32::from(c)),
        })
        .collect()
}

/// BIP-32 test vector 5 keys at depth zero with a parent fingerprint or a child number.
const TV5_KEYS: [&str; 2] = [
    "xpub661no6RGEX3uJkY4bNnPcw4URcQTrSibUZ4NqJEw5eBkv7ovTwgiT91XX27VbEXGENhYRCf7hyEbWrR3FewATdCEebj6znwMfQkhRYHRLpJ",
    "xpub661MyMwAuDcm6CRQ5N4qiHKrJ39Xe1R1NyfouMKTTWcguwVcfrZJaNvhpebzGerh7gucBvzEQWRugZDuDXjNDRmXzSZe4c7mnTK97pTvGS8",
];

#[test]
fn xpub_references_refuse_invalid_master_keys() {
    let mut store = LabelStore::new(NET);
    for key in TV5_KEYS {
        let set = store.set_label(Bip329Type::Xpub, key, None, "x");
        assert_eq!(set, Err(WalletError::InvalidLabelRecord));
        let line = format!(r#"{{"type":"xpub","ref":"{key}","label":"x"}}"#);
        assert_eq!(
            store.import_jsonl(&line),
            Err(WalletError::InvalidLabelRecord)
        );
    }
    assert!(store.is_empty());
}
