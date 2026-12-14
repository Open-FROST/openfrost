//! These tests check that the card example in the module doc parses and matches the encoder.

#![forbid(unsafe_code)]

use ofw_json::{Limits, Value};
use ofw_wallet::{
    Bip329Type, LabelStore, WalletCard, WalletDescriptor, WalletError, WalletNetwork,
};

const DOC: &str = include_str!("../../../../doc/modules/ofw-wallet.md");
const SECTION: &str = "## Wallet card format, version 1";
const FENCE: &str = "```";
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAX_CARD_BYTES: usize = 2 * 1024 * 1024;
const CHECKSUM: &str = "#kjk9q86c";
const LIMITS: Limits = Limits {
    max_bytes: 2 * 1024 * 1024,
    max_values: 262_144,
    max_depth: 16,
};

/// Returns the first JSON block of the card format section.
fn doc_example() -> &'static str {
    let section = &DOC[DOC.find(SECTION).expect("card format section")..];
    let opening = format!("{FENCE}json\n");
    let start = section.find(&opening).expect("example block") + opening.len();
    let len = section[start..].find(FENCE).expect("end of example block");
    &section[start..start + len]
}

fn json(text: &str) -> Value {
    ofw_json::parse(text.as_bytes(), LIMITS).unwrap()
}

#[test]
fn the_documented_card_example_parses_and_matches_the_encoder() {
    let card = WalletCard::parse_json(doc_example(), WalletNetwork::Main).unwrap();
    assert_eq!(card.threshold, Some((2, 3)));
    assert_eq!(card.signers.len(), 3);
    assert_eq!(card.signers[0].fingerprint, Some([0x73, 0xc5, 0xda, 0x0a]));
    let labels = card.labels.as_ref().unwrap();
    let origin = Some("tr([73c5da0a/86'/0'/0'])");
    let txid = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
    assert_eq!(
        labels.label_for(Bip329Type::Tx, txid, origin),
        Some("Genesis")
    );
    assert_eq!(json(&card.to_json().unwrap()), json(doc_example()));
}

#[test]
fn additional_numbers_in_labels_may_be_any_json_number() {
    let example = doc_example().replace(
        r#""label": "Genesis","#,
        r#""label": "Genesis", "value": -5000, "rate": { "USD": 105620.50 },"#,
    );
    assert_ne!(example, doc_example());
    let card = WalletCard::parse_json(&example, WalletNetwork::Main).unwrap();
    assert_eq!(json(&card.to_json().unwrap()), json(doc_example()));
}

/// Returns the first code span of each item of the doc list after `lead`, with `XPUB` replaced.
fn doc_descriptors(lead: &str) -> Vec<String> {
    let start = DOC.find(lead).expect("descriptor list") + lead.len();
    DOC[start..]
        .lines()
        .skip_while(|line| !line.starts_with("- `"))
        .take_while(|line| line.starts_with("- `"))
        .filter_map(|line| line.split('`').nth(1))
        .map(|text| text.replace("XPUB", MAIN_XPUB))
        .collect()
}

#[test]
fn the_documented_descriptor_examples_hold() {
    let accepted = doc_descriptors("The parser accepts each descriptor in this list.");
    let refused = doc_descriptors("The parser refuses each descriptor in this list.");
    assert!(accepted.len() >= 4 && refused.len() >= 4);
    for text in accepted {
        assert!(
            WalletDescriptor::parse(&text, WalletNetwork::Main).is_ok(),
            "{text}"
        );
    }
    for text in refused {
        let parsed = WalletDescriptor::parse(&text, WalletNetwork::Main);
        assert_eq!(parsed.err(), Some(WalletError::InvalidDescriptor), "{text}");
    }
}

/// Returns the compact example card with `labels` as the members of its label array.
fn card_with_labels(labels: &str) -> String {
    let compact = WalletCard::parse_json(doc_example(), WalletNetwork::Main)
        .unwrap()
        .to_json()
        .unwrap();
    let start = compact.find(r#""labels":["#).unwrap();
    format!(r#"{}"labels":[{labels}]}}"#, &compact[..start])
}

/// Returns a compact card without the descriptor checksum, with `extra` more bytes of label.
fn card_without_checksum(extra: usize) -> String {
    let labels: Vec<String> = (1..=32)
        .map(|i| {
            let len = if i == 32 { 1_000 + extra } else { 65_536 };
            let fill = if i == 32 { "b" } else { "a" };
            format!(
                r#"{{"type":"tx","ref":"{i:064x}","label":"{}"}}"#,
                fill.repeat(len)
            )
        })
        .collect();
    card_with_labels(&labels.join(",")).replace(CHECKSUM, "")
}

#[test]
fn the_canonical_encoding_must_fit_the_cap_too() {
    let base = card_without_checksum(0).len();
    let fill = MAX_CARD_BYTES - base;
    let at_cap = card_without_checksum(fill);
    assert_eq!(at_cap.len(), MAX_CARD_BYTES);
    let parsed = WalletCard::parse_json(&at_cap, WalletNetwork::Main);
    assert_eq!(parsed.err(), Some(WalletError::InvalidWalletCard));
    let fits = card_without_checksum(fill - CHECKSUM.len());
    let card = WalletCard::parse_json(&fits, WalletNetwork::Main).unwrap();
    assert_eq!(card.to_json().unwrap().len(), MAX_CARD_BYTES);
}

#[test]
fn the_card_limits_bound_the_label_array() {
    let skipped = vec![r#"{"type":"spscan"}"#; 100_001].join(",");
    let card = WalletCard::parse_json(&card_with_labels(&skipped), WalletNetwork::Main).unwrap();
    assert!(card.labels.unwrap().is_empty());
}

/// Returns the address record of the example card with `members` added.
fn addr_record(members: &str) -> String {
    let addr = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
    format!(r#"{{"type":"addr","ref":"{addr}","label":"Savings"{members}}}"#)
}

#[test]
fn embedded_records_take_the_card_decoding_limits() {
    let heights: Vec<String> = (700_000..775_000).map(|h| h.to_string()).collect();
    let long = addr_record(&format!(r#","heights":[{}]"#, heights.join(",")));
    assert!(long.len() > 512 * 1024);
    for record in [long, addr_record(r#","x":[[[[1]]]]"#)] {
        let mut store = LabelStore::new(WalletNetwork::Main);
        assert_eq!(
            store.import_jsonl(&record),
            Err(WalletError::InvalidLabelRecord)
        );
        let card = WalletCard::parse_json(&card_with_labels(&record), WalletNetwork::Main);
        assert_eq!(card.unwrap().labels.unwrap().len(), 1);
    }
}

#[test]
fn the_canonical_encoding_writes_unicode_and_slashes_raw() {
    let fill = MAX_CARD_BYTES - card_without_checksum(0).len() - CHECKSUM.len();
    let fits = card_without_checksum(fill);
    let at = fits.find(r#""label":"bbb"#).unwrap() + r#""label":""#.len();
    for spelling in ["\u{e9}/", r"é\/"] {
        let mut input = fits.clone();
        input.replace_range(at..at + 3, spelling);
        let card = WalletCard::parse_json(&input, WalletNetwork::Main).unwrap();
        let json = card.to_json().unwrap();
        assert_eq!(json.len(), MAX_CARD_BYTES);
        assert!(json.contains("\"label\":\"\u{e9}/b"));
    }
}
