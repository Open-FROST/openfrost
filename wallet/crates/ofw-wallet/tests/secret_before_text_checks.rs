//! These tests check that every free-text field reports a pasted secret as a secret, also when the
//! field breaks another rule too.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip21Uri, Bip329Type, LabelStore, WalletCard, WalletDescriptor,
    WalletError, WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const MAIN_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;

#[test]
fn a_label_with_a_secret_and_a_bidi_control_is_a_secret() {
    let mut store = LabelStore::new(NET);
    let label = format!("pay\u{202e}{MAIN_WIF}");
    let set = store.set_label(Bip329Type::Tx, TXID, None, &label);
    assert_eq!(set, Err(WalletError::PrivateKeyRefused));
    let line = format!(r#"{{"type":"tx","ref":"{TXID}","label":"pay\u202e{MAIN_WIF}"}}"#);
    assert_eq!(
        store.import_jsonl(&line),
        Err(WalletError::PrivateKeyRefused)
    );
}

#[test]
fn a_card_name_with_a_secret_and_a_control_is_a_secret() {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let descriptor = attach_descriptor_checksum(&body).unwrap();
    let card = WalletCard {
        version: WALLET_CARD_VERSION,
        name: format!("vault\u{202e}{MAIN_WIF}\n"),
        network: NET,
        threshold: None,
        descriptor: WalletDescriptor::parse(&descriptor, NET).unwrap(),
        birthday_height: 840_000,
        signers: Vec::new(),
        labels: None,
    };
    assert_eq!(card.to_json(), Err(WalletError::PrivateKeyRefused));
}

#[test]
fn a_bip21_label_with_a_secret_and_a_line_feed_is_a_secret() {
    let uri = format!("bitcoin:{MAIN_ADDR}?label={MAIN_WIF}%0A");
    assert_eq!(
        Bip21Uri::parse(&uri, NET).err(),
        Some(WalletError::PrivateKeyRefused)
    );
}
