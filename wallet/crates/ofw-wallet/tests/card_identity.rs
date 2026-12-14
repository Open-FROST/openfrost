//! These tests check that a card names each signer device once, with manufacturer and id in ASCII.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, CardSigner, WalletCard, WalletDescriptor, WalletError,
    WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const NET: WalletNetwork = WalletNetwork::Main;

fn signer(slot: u16, manufacturer: &str, id: &str) -> CardSigner {
    CardSigner {
        slot,
        name: format!("Signer{slot}"),
        kind: "frostsnap".into(),
        manufacturer: manufacturer.into(),
        id: id.into(),
        fingerprint: None,
    }
}

fn two_of_two(first: CardSigner, second: CardSigner) -> WalletCard {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let descriptor = attach_descriptor_checksum(&body).unwrap();
    WalletCard {
        version: WALLET_CARD_VERSION,
        name: "Family".into(),
        network: NET,
        threshold: Some((2, 2)),
        descriptor: WalletDescriptor::parse(&descriptor, NET).unwrap(),
        birthday_height: 840_000,
        signers: vec![first, second],
        labels: None,
    }
}

#[test]
fn manufacturer_and_id_must_be_ascii() {
    for (manufacturer, id) in [("Stra\u{df}e", "dev-1"), ("Frostsnap", "d\u{e9}v-1")] {
        let card = two_of_two(signer(1, manufacturer, id), signer(2, "Frostsnap", "dev-2"));
        assert_eq!(
            card.to_json(),
            Err(WalletError::InvalidWalletCard),
            "{manufacturer} {id}"
        );
    }
    let json = two_of_two(
        signer(1, "Frostsnap", "dev-1"),
        signer(2, "Frostsnap", "dev-2"),
    )
    .to_json()
    .unwrap();
    let escaped = json.replacen("Frostsnap", "Stra\\u00dfe", 1);
    assert_ne!(escaped, json);
    assert_eq!(
        WalletCard::parse_json(&escaped, NET),
        Err(WalletError::InvalidWalletCard)
    );
}

#[test]
fn ascii_spellings_of_one_device_still_count_once() {
    let twice = two_of_two(
        signer(1, "STRASSE", "Dev-1"),
        signer(2, " strasse ", "dev-1 "),
    );
    assert_eq!(twice.to_json(), Err(WalletError::InvalidWalletCard));
    let distinct = two_of_two(signer(1, "STRASSE", "dev-1"), signer(2, "STRASSE", "dev-2"));
    assert!(distinct.to_json().is_ok());
}
