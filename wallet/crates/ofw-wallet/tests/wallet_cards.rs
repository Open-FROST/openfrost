//! These tests check public wallet card parsing, validation, encoding, and redaction.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip329Type, CardSigner, LabelStore, WalletCard, WalletDescriptor,
    WalletError, WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const MAIN_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const NET: WalletNetwork = WalletNetwork::Main;

fn main_descriptor() -> WalletDescriptor {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    WalletDescriptor::parse(&attach_descriptor_checksum(&body).unwrap(), NET).unwrap()
}

fn signer(slot: u16, name: &str, kind: &str, fp: Option<[u8; 4]>) -> CardSigner {
    CardSigner {
        slot,
        name: name.into(),
        kind: kind.into(),
        manufacturer: "OpenFROST".into(),
        id: format!("{kind}-{slot}"),
        fingerprint: fp,
    }
}

fn sample_card() -> WalletCard {
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Addr, MAIN_ADDR, None, "SecretVaultLabel")
        .unwrap();
    let fp = Some([0x73, 0xc5, 0xda, 0x0a]);
    WalletCard {
        version: WALLET_CARD_VERSION,
        name: "FamilyTreasurySecret".into(),
        network: NET,
        threshold: Some((2, 3)),
        descriptor: main_descriptor(),
        birthday_height: 840_000,
        signers: vec![
            signer(1, "AlicePhoneSecret", "phone", fp),
            signer(2, "BobFrostsnap", "frostsnap", None),
            signer(3, "CarolNostr", "nostr", None),
        ],
        labels: Some(labels),
    }
}

#[test]
fn wallet_card_round_trip_and_schema_validation() {
    let card = sample_card();
    let json = card.to_json().unwrap();
    assert_eq!(WalletCard::parse_json(&json, NET).unwrap(), card);
    assert_eq!(
        WalletCard::parse_json(&json, WalletNetwork::Signet),
        Err(WalletError::WrongNetwork)
    );
    let bad_t = json.replace("\"t\":2,\"n\":3", "\"t\":4,\"n\":3");
    let dup = json.replace("\"slot\":2", "\"slot\":1");
    for bad in [bad_t, dup] {
        assert_eq!(
            WalletCard::parse_json(&bad, NET),
            Err(WalletError::InvalidWalletCard)
        );
    }
}

#[test]
fn wallet_card_validate_enforces_network_threshold_and_secret_refusal() {
    let mut card = sample_card();
    card.network = WalletNetwork::Signet;
    assert_eq!(card.validate(), Err(WalletError::WrongNetwork));
    card.network = NET;
    card.threshold = Some((4, 3));
    assert_eq!(card.validate(), Err(WalletError::InvalidWalletCard));
    card.threshold = None;
    card.name = format!("vault_{MAIN_XPRV}");
    assert_eq!(card.validate(), Err(WalletError::PrivateKeyRefused));
}

#[test]
fn the_only_public_encoder_refuses_cards_that_import_would_refuse() {
    let mut wrong_net = sample_card();
    wrong_net.network = WalletNetwork::Signet;
    assert_eq!(wrong_net.to_json(), Err(WalletError::WrongNetwork));
    let mut secret_name = sample_card();
    secret_name.name = format!("vault {MAIN_WIF}");
    assert_eq!(secret_name.to_json(), Err(WalletError::PrivateKeyRefused));
    let mut bad_signer = sample_card();
    bad_signer.signers[0].kind = String::new();
    assert_eq!(bad_signer.to_json(), Err(WalletError::InvalidWalletCard));
}

#[test]
fn card_round_trip_keeps_signer_manufacturer_and_id() {
    let mut card = sample_card();
    card.signers[1].manufacturer = "Frostsnap".into();
    card.signers[1].id = "fs-0042".into();
    let json = card.to_json().unwrap();
    assert!(json.contains(r#""kind":"frostsnap","manufacturer":"Frostsnap","id":"fs-0042""#));
    assert_eq!(WalletCard::parse_json(&json, NET).unwrap(), card);
    let missing = json.replace(r#","manufacturer":"Frostsnap""#, "");
    assert_eq!(
        WalletCard::parse_json(&missing, NET),
        Err(WalletError::InvalidWalletCard)
    );
    let secret_id = json.replace("fs-0042", MAIN_WIF);
    assert_eq!(
        WalletCard::parse_json(&secret_id, NET),
        Err(WalletError::PrivateKeyRefused)
    );
}

#[test]
fn card_skips_unknown_label_types_like_jsonl_import() {
    let card = sample_card();
    let json = card.to_json().unwrap();
    let future = r#"{"type":"future","ref":"future_ref","label":"Ignored"}"#;
    let with_future = json.replace(r#""labels":["#, &format!(r#""labels":[{future},"#));
    assert_ne!(with_future, json);
    assert_eq!(WalletCard::parse_json(&with_future, NET), Ok(card));
    let no_type = with_future.replace(r#""type":"future","#, "");
    assert_eq!(
        WalletCard::parse_json(&no_type, NET),
        Err(WalletError::InvalidLabelRecord)
    );
}

#[test]
fn card_labels_past_the_secret_scan_budget_are_a_typed_refusal() {
    let json = sample_card().to_json().unwrap();
    let flood = json.replace("SecretVaultLabel", &"5H".repeat(300));
    assert_eq!(
        WalletCard::parse_json(&flood, NET),
        Err(WalletError::PrivateKeyRefused)
    );
}

#[test]
fn wallet_card_labels_round_trip_independent_of_insert_order() {
    let mut card = sample_card();
    let mut labels = LabelStore::new(NET);
    let other = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
    labels
        .set_label(Bip329Type::Tx, other, None, "Second")
        .unwrap();
    labels
        .set_label(Bip329Type::Addr, MAIN_ADDR, None, "First")
        .unwrap();
    card.labels = Some(labels);
    let json = card.to_json().unwrap();
    assert_eq!(WalletCard::parse_json(&json, NET).unwrap(), card);
}

#[test]
fn wallet_card_debug_omits_names_kinds_descriptor_and_labels() {
    let card = sample_card();
    let mut custom = signer(9, "Alice", "SecretCustomDeviceKind", Some([1, 2, 3, 4]));
    custom.manufacturer = "SecretMaker".into();
    custom.id = "SecretSerial".into();
    let blob = format!("{card:?} {:?} {custom:?}", card.signers[0]);
    for secret in [
        MAIN_XPUB,
        MAIN_ADDR,
        "SecretVaultLabel",
        "FamilyTreasurySecret",
        "AlicePhoneSecret",
        "73c5da0a",
        "SecretCustomDeviceKind",
        "SecretMaker",
        "SecretSerial",
    ] {
        assert!(!blob.contains(secret), "Debug leaked {secret}");
    }
}

#[test]
fn one_device_counted_twice_is_refused() {
    let mut twice = sample_card();
    twice.signers[1].manufacturer = " openfrost".into();
    twice.signers[1].id = twice.signers[0].id.to_uppercase();
    assert_eq!(twice.to_json(), Err(WalletError::InvalidWalletCard));
    let json = sample_card().to_json().unwrap();
    let copied = json.replace("\"id\":\"frostsnap-2\"", "\"id\":\"phone-1\"");
    assert_ne!(copied, json);
    assert_eq!(
        WalletCard::parse_json(&copied, NET),
        Err(WalletError::InvalidWalletCard)
    );
}

#[test]
fn a_threshold_card_names_every_signer() {
    for kept in [0, 2] {
        let mut short = sample_card();
        short.signers.truncate(kept);
        assert_eq!(
            short.to_json(),
            Err(WalletError::InvalidWalletCard),
            "{kept}"
        );
    }
    let json = sample_card().to_json().unwrap();
    let start = json.find("\"signers\":[").unwrap();
    let end = start + json[start..].find(']').unwrap();
    let emptied = format!("{}\"signers\":[{}", &json[..start], &json[end..]);
    assert_eq!(
        WalletCard::parse_json(&emptied, NET),
        Err(WalletError::InvalidWalletCard)
    );
    let mut single = sample_card();
    single.threshold = None;
    single.signers.clear();
    assert!(single.to_json().is_ok());
}

/// Returns an `addr` record with a BIP-329 `heights` history of more than 64 JSON values.
fn addr_with_history() -> String {
    let heights: Vec<String> = (800_000..800_100).map(|h| h.to_string()).collect();
    format!(
        r#"{{"type":"addr","ref":"{MAIN_ADDR}","label":"Shop","heights":[{}]}}"#,
        heights.join(",")
    )
}

#[test]
fn an_address_history_imports_from_json_lines_and_cards() {
    let mut store = LabelStore::new(NET);
    assert_eq!(store.import_jsonl(&addr_with_history()), Ok(1));
    assert_eq!(
        store.label_for(Bip329Type::Addr, MAIN_ADDR, None),
        Some("Shop")
    );
    let json = sample_card().to_json().unwrap();
    let body = json.strip_suffix("]}").unwrap();
    let card = WalletCard::parse_json(&format!("{body},{}]}}", addr_with_history()), NET).unwrap();
    let labels = card.labels.unwrap();
    assert_eq!(
        labels.label_for(Bip329Type::Addr, MAIN_ADDR, None),
        Some("Shop")
    );
}

#[test]
fn every_card_text_field_refuses_hidden_controls() {
    let fields: [fn(&mut WalletCard) -> &mut String; 5] = [
        |card| &mut card.name,
        |card| &mut card.signers[0].name,
        |card| &mut card.signers[0].kind,
        |card| &mut card.signers[0].manufacturer,
        |card| &mut card.signers[0].id,
    ];
    let json = sample_card().to_json().unwrap();
    for field in fields {
        let mut card = sample_card();
        let original = field(&mut card).clone();
        field(&mut card).push('\u{202e}');
        assert_eq!(card.to_json(), Err(WalletError::InvalidWalletCard));
        let needle = format!("\"{original}\"");
        let hidden = json.replacen(&needle, &format!("\"{original}\\u202e\""), 1);
        assert_ne!(hidden, json);
        assert_eq!(
            WalletCard::parse_json(&hidden, NET),
            Err(WalletError::InvalidWalletCard)
        );
    }
}

#[test]
fn card_labels_refuse_invalid_master_keys() {
    let tv5 = "xpub661MyMwAuDcm6CRQ5N4qiHKrJ39Xe1R1NyfouMKTTWcguwVcfrZJaNvhpebzGerh7gucBvzEQWRugZDuDXjNDRmXzSZe4c7mnTK97pTvGS8";
    let json = sample_card().to_json().unwrap();
    let body = json.strip_suffix("]}").unwrap();
    let label = format!(r#"{{"type":"xpub","ref":"{tv5}","label":"x"}}"#);
    assert_eq!(
        WalletCard::parse_json(&format!("{body},{label}]}}"), NET),
        Err(WalletError::InvalidLabelRecord)
    );
}
