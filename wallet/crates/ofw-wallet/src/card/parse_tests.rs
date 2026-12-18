//! These tests check that parsing the labels of a card does work linear in the label count.

use super::parse_card_json;
use crate::bip329::serializations_during;
use crate::{
    attach_descriptor_checksum, LabelStore, WalletCard, WalletDescriptor, WalletNetwork,
    MAX_CARD_BYTES, WALLET_CARD_VERSION,
};

const NET: WalletNetwork = WalletNetwork::Main;
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";

/// Most serializations one parsed label may cost: its old and its new byte count.
const SERIALIZATIONS_PER_RECORD: usize = 2;

/// Bytes that the card adds around its label array, such as the descriptor and the name.
const CARD_FRAME_BYTES: usize = 4 * 1024;

/// Returns one label line per account for one outpoint, with alternating freeze flags.
fn same_outpoint_lines(count: usize) -> Vec<String> {
    (0..count)
        .map(|account| {
            let flag = account % 2 == 1;
            format!(
                r#"{{"type":"output","ref":"{TXID}:0","origin":"tr([{account:08x}])","spendable":{flag}}}"#
            )
        })
        .collect()
}

fn card_with_labels(count: usize) -> String {
    let mut labels = LabelStore::new(NET);
    labels
        .import_jsonl(&same_outpoint_lines(count).join("\n"))
        .unwrap();
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let descriptor = attach_descriptor_checksum(&body).unwrap();
    WalletCard {
        version: WALLET_CARD_VERSION,
        name: "Family".into(),
        network: NET,
        threshold: None,
        descriptor: WalletDescriptor::parse(&descriptor, NET).unwrap(),
        birthday_height: 840_000,
        signers: Vec::new(),
        labels: Some(labels),
    }
    .to_json()
    .unwrap()
}

#[test]
fn a_card_at_the_size_cap_parses_its_labels_with_linear_work() {
    let line_bytes = same_outpoint_lines(1)[0].len() + 1;
    let count = (MAX_CARD_BYTES - CARD_FRAME_BYTES) / line_bytes;
    let json = card_with_labels(count);
    let work = serializations_during(|| {
        let card = parse_card_json(&json, NET).unwrap();
        assert_eq!(card.labels.map(|labels| labels.len()), Some(count));
    });
    let bound = SERIALIZATIONS_PER_RECORD * count;
    assert!(
        work <= bound,
        "{count} card labels cost {work} serializations"
    );
}
