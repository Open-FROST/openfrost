//! These tests check the one empty-record rule. No path stores a record with no label and no
//! flag. The stored records also never depend on how an import splits its lines.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip329Type, LabelStore, WalletCard, WalletDescriptor,
    WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const ACCOUNT_A: &str = "tr([11111111])";
const ACCOUNT_B: &str = "tr([22222222])";
const NET: WalletNetwork = WalletNetwork::Main;

/// Returns one JSON line of `record_type` for `TXID`, or for its first output, with the given
/// extra members.
fn line(record_type: &str, members: &str) -> String {
    let reference = if record_type == "output" {
        format!("{TXID}:0")
    } else {
        TXID.to_owned()
    };
    format!(r#"{{"type":"{record_type}","ref":"{reference}"{members}}}"#)
}

fn imported(lines: &[String]) -> LabelStore {
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&lines.join("\n")).unwrap();
    store
}

fn imported_line_by_line(lines: &[String]) -> LabelStore {
    let mut store = LabelStore::new(NET);
    for line in lines {
        store.import_jsonl(line).unwrap();
    }
    store
}

#[test]
fn records_without_a_label_or_a_flag_are_never_stored() {
    for lone in [
        line("tx", ""),
        line("tx", r#","height":840000"#),
        line("tx", &format!(r#","origin":"{ACCOUNT_A}""#)),
        line("tx", r#","label":null"#),
        format!(r#"{{"type":"addr","ref":"{MAIN_ADDR}","heights":[840000]}}"#),
    ] {
        let mut store = LabelStore::new(NET);
        assert_eq!(store.import_jsonl(&lone), Ok(1), "{lone}");
        assert!(store.is_empty(), "{lone}");
        assert_eq!(store.export_jsonl(), "", "{lone}");
    }
}

#[test]
fn a_blank_label_clears_alike_by_import_and_by_set_label() {
    let start = [
        line("tx", r#","label":"Rent""#),
        line("tx", &format!(r#","origin":"{ACCOUNT_A}","label":"Mine""#)),
    ];
    let mut by_import = imported(&start);
    by_import
        .import_jsonl(&line(
            "tx",
            &format!(r#","origin":"{ACCOUNT_A}","label":" ""#),
        ))
        .unwrap();
    let mut by_set = imported(&start);
    by_set
        .set_label(Bip329Type::Tx, TXID, Some(ACCOUNT_A), " ")
        .unwrap();
    assert!(by_set.is_empty());
    assert_eq!(by_import, by_set);
}

#[test]
fn a_flag_that_an_earlier_line_set_keeps_a_cleared_record_in_any_batching() {
    let lines = [
        line(
            "output",
            &format!(r#","origin":"{ACCOUNT_A}","spendable":false"#),
        ),
        line("output", r#","label":"Cold""#),
        line("output", r#","label":" ""#),
    ];
    let batch = imported(&lines);
    assert_eq!(batch.len(), 2);
    assert_eq!(
        batch.export_jsonl(),
        imported_line_by_line(&lines).export_jsonl()
    );
}

/// Returns lines that mix labels, blank labels, omitted labels, origins, and freeze flags.
fn mixed_lines() -> Vec<String> {
    let a = format!(r#","origin":"{ACCOUNT_A}""#);
    let b = format!(r#","origin":"{ACCOUNT_B}""#);
    vec![
        line("output", &format!(r#"{a},"spendable":false"#)),
        line("output", r#","label":"Cold""#),
        line("output", r#","label":" ""#),
        line("output", &format!(r#"{b},"label":"B""#)),
        line("tx", r#","label":"Pay""#),
        line("tx", &a),
        line("tx", &format!(r#"{a},"label":"A pay""#)),
        line("tx", r#","label":" ""#),
        line("output", &format!(r#"{a},"label":" ""#)),
        line("output", &format!(r#"{b},"spendable":true"#)),
        line("tx", &format!(r#"{a},"label":"\t""#)),
        line("output", &format!(r#"{b},"label":"\n""#)),
        format!(r#"{{"type":"addr","ref":"{MAIN_ADDR}","heights":[1]}}"#),
        line("output", r#","origin":"tr([33333333])","label":" ""#),
        line("output", r#","origin":"tr([33333333])","value":1"#),
    ]
}

#[test]
fn every_split_of_an_import_gives_the_same_store() {
    let lines = mixed_lines();
    let batch = imported(&lines);
    let export = batch.export_jsonl();
    for split in 0..=lines.len() {
        let mut store = imported(&lines[..split]);
        store.import_jsonl(&lines[split..].join("\n")).unwrap();
        assert_eq!(store.export_jsonl(), export, "split at {split}");
        assert_eq!(store, batch, "split at {split}");
    }
    assert_eq!(imported_line_by_line(&lines), batch);
}

#[test]
fn a_card_stores_no_record_without_a_label_or_a_flag() {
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
    let labels = format!(r#""labels":[{}]"#, mixed_lines().join(","));
    let json = card.to_json().unwrap().replace(r#""labels":[]"#, &labels);
    let parsed = WalletCard::parse_json(&json, NET).unwrap();
    assert_eq!(parsed.labels.unwrap(), imported(&mixed_lines()));
}

#[test]
fn a_blank_line_for_an_absent_key_clears_alike_by_import_and_by_set_label() {
    let op = format!("{TXID}:0");
    for (start, origin) in [
        (
            line("output", r#","label":"Shared","spendable":false"#),
            ACCOUNT_B,
        ),
        (
            line("output", r#","label":"Cold","spendable":false"#),
            ACCOUNT_A,
        ),
    ] {
        let blank = line("output", &format!(r#","origin":"{origin}","label":" ""#));
        let mut by_set = imported(std::slice::from_ref(&start));
        by_set
            .set_label(Bip329Type::Output, &op, Some(origin), " ")
            .unwrap();
        assert_eq!(by_set.len(), 1);
        assert_eq!(imported(&[start.clone(), blank.clone()]), by_set);
        assert_eq!(imported_line_by_line(&[start, blank]), by_set);
    }
}

#[test]
fn an_empty_line_for_an_absent_key_creates_nothing_on_a_flagged_outpoint() {
    let empty = line(
        "output",
        &format!(r#","origin":"{ACCOUNT_B}","value":50000"#),
    );
    for start in [
        line("output", r#","label":"Shared","spendable":false"#),
        line("output", r#","spendable":false"#),
    ] {
        let expected = imported(std::slice::from_ref(&start));
        assert_eq!(expected.len(), 1);
        assert_eq!(imported(&[start.clone(), empty.clone()]), expected);
        assert_eq!(imported(&[empty.clone(), start.clone()]), expected);
        assert_eq!(imported_line_by_line(&[start, empty.clone()]), expected);
    }
}
