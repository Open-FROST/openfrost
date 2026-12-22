use super::*;
use crate::fixtures;
use ofw_wallet::{LabelStore, WalletCard, WalletNetwork};

#[test]
fn endpoints_are_literal_addresses_or_dns_names_and_nonzero_decimal_ports() {
    for valid in [
        "localhost",
        "127.0.0.1",
        "2001:db8::1",
        "core-2.example",
        "node.onion",
    ] {
        assert!(valid_host(valid), "{valid}");
    }
    for invalid in [
        "",
        "-a",
        "a-",
        "a..b",
        "local host",
        "http://node",
        "user@node",
        "node:12",
        "127.0.0.999",
        "1.2",
        "x\n",
        "x\u{202e}",
        "[::1]",
        "/tmp",
    ] {
        assert!(!valid_host(invalid), "{invalid}");
    }
    assert!(!valid_host(&"a".repeat(64)));
}
#[test]
fn port_numbers() {
    for invalid in ["", "+1", "0", "-1", " 1", "001234", "65536", "80\n"] {
        assert!(!valid_port(invalid));
    }
    for valid in ["1", "80", "65535"] {
        assert!(valid_port(valid));
    }
}

#[test]
fn previews_merge_by_reference_skip_unknowns_and_never_echo_rejected_values() {
    let record = |label: &str| format!(r#"{{"type":"tx","ref":"{:064x}","label":"{label}"}}"#, 1);
    let flag = format!(
        r#"{{"type":"output","ref":"{:064x}:0","spendable":false}}"#,
        1
    );
    let input = [
        record("A"),
        String::new(),
        record("B"),
        flag,
        "private garbage".into(),
        r#"{"type":"future"}"#.into(),
    ]
    .join("\r\n");
    let result = preview(&input, WalletNetwork::Signet).unwrap();
    assert_eq!(result.labels, 1);
    assert_eq!(
        result.refusals,
        ["Line 5: invalid record", "Line 6: unknown type"]
    );
    assert_eq!(
        preview(&(input + "\n" + &record(" ")), WalletNetwork::Signet)
            .unwrap()
            .labels,
        0
    );
}

#[test]
fn refuse_excess_input_as_a_whole() {
    for input in [
        " ".repeat(MAX_INPUT + 1),
        "bad\n".repeat(MAX_LINES + 1),
        "\n ".into(),
    ] {
        assert!(preview(&input, WalletNetwork::Signet).is_err());
    }
}

#[test]
fn signet_card_and_descriptor_round_trip_together() {
    let w = fixtures::normal();
    let info = Info::new(&w);
    let json = info.card(&w.signers).unwrap();
    let card = WalletCard::parse_json(&json, WalletNetwork::Signet).unwrap();
    assert_eq!(card.name, w.name);
    assert_eq!(card.birthday_height, w.settings.birthday);
    assert_eq!(card.threshold, Some(w.threshold));
    assert_eq!(card.signers.len(), w.signers.len());
    assert_eq!(
        card.descriptor.to_canonical_string(),
        info.descriptor().unwrap().to_canonical_string()
    );
    assert!(!format!(
        "{:?} {:?} {:?}",
        w.settings, w.settings.backend, w.settings.slots
    )
    .contains("127.0.0.1"));
}

#[test]
fn label_text_round_trips_all_three_sources_and_freezes() {
    let w = fixtures::normal();
    let before = w.issuance.clone();
    let export = labels(
        WalletNetwork::Signet,
        &w.transactions,
        &w.coins,
        &w.issuance,
    )
    .unwrap()
    .json;
    for value in [
        "Opening transfer",
        "Workshop fund",
        "Project deposit",
        r#""spendable":false"#,
    ] {
        assert!(export.contains(value), "{value}");
    }
    let mut parsed = LabelStore::new(WalletNetwork::Signet);
    parsed.import_jsonl(&export).unwrap();
    assert_eq!(parsed.export_jsonl(), export);
    assert_eq!(w.issuance, before);
}
