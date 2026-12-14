//! These tests check that the card example in the module doc parses and matches the encoder.

#![forbid(unsafe_code)]

use ofw_json::{Limits, Value};
use ofw_wallet::{Bip329Type, WalletCard, WalletNetwork};

const DOC: &str = include_str!("../../../../doc/modules/ofw-wallet.md");
const SECTION: &str = "## Wallet card format, version 1";
const FENCE: &str = "```";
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
