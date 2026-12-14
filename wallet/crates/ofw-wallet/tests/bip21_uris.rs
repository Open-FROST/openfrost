//! These tests check BIP-21 payment URI parsing, encoding, and refusal rules.

#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::Address;
use ofw_wallet::{Bip21Uri, WalletError, WalletNetwork, MAX_BIP21_LEN};

const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const SIGNET_TR_ADDR: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
const MAIN_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";

fn parse_main(uri: &str) -> Result<Bip21Uri, WalletError> {
    Bip21Uri::parse(uri, WalletNetwork::Main)
}

#[test]
fn bip21_parse_and_round_trip_preserve_fields() {
    let raw = format!(
        "BITCOIN:{MAIN_ADDR}?amount=0.00125&label=Coffee%20%E2%98%95&message=Order%20%2342&ext=ok"
    );
    let uri = parse_main(&raw).unwrap();
    assert_eq!(uri.network(), WalletNetwork::Main);
    assert_eq!(uri.address().to_string(), MAIN_ADDR);
    assert_eq!(uri.amount_sats(), Some(125_000));
    assert_eq!(
        (uri.label(), uri.message()),
        (Some("Coffee ☕"), Some("Order #42"))
    );
    assert_eq!(parse_main(&uri.encode()).unwrap(), uri);
}

#[test]
fn bip21_refuses_mixed_case_wrong_net_nul_duplicate_and_req() {
    let mixed = "bitcoin:Bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
    assert_eq!(parse_main(mixed), Err(WalletError::InvalidAddress));
    let wrong = format!("bitcoin:{SIGNET_TR_ADDR}");
    assert_eq!(parse_main(&wrong), Err(WalletError::WrongNetwork));
    for bad in ["label=a%00b", "amount=1&amount=2"] {
        let uri = format!("bitcoin:{MAIN_ADDR}?{bad}");
        assert_eq!(parse_main(&uri), Err(WalletError::InvalidUri), "{bad}");
    }
    let req = format!("bitcoin:{MAIN_ADDR}?req-unknown=1");
    assert_eq!(parse_main(&req), Err(WalletError::UnknownRequiredParam));
}

#[test]
fn bip21_decodes_keys_for_req_dups_and_rejects_controls_bidi_and_secrets() {
    let req = format!("bitcoin:{MAIN_ADDR}?%72eq-foo=1");
    assert_eq!(parse_main(&req), Err(WalletError::UnknownRequiredParam));
    for bad in [
        "amount=1&%61mount=2",
        "label=line1%0Aline2",
        "message=pay%E2%80%AE100",
    ] {
        let uri = format!("bitcoin:{MAIN_ADDR}?{bad}");
        assert_eq!(parse_main(&uri), Err(WalletError::InvalidUri), "{bad}");
    }
    let sec = format!("bitcoin:{MAIN_ADDR}?label={MAIN_WIF}");
    assert_eq!(parse_main(&sec), Err(WalletError::PrivateKeyRefused));
    let addr = Address::from_str(MAIN_ADDR).unwrap().assume_checked();
    assert_eq!(
        Bip21Uri::new(WalletNetwork::Main, addr, None, Some("a\tb".into()), None),
        Err(WalletError::InvalidUri)
    );
}

#[test]
fn bip21_preserves_case_sensitive_keys_and_optional_query_syntax() {
    let cap_req = format!("bitcoin:{MAIN_ADDR}?REQ-foo=1");
    assert_eq!(parse_main(&cap_req).unwrap().amount_sats(), None);
    let cap_amt = format!("bitcoin:{MAIN_ADDR}?Amount=1&amount=0.5&foo&message=Pay?now");
    let parsed = parse_main(&cap_amt).unwrap();
    assert_eq!(parsed.amount_sats(), Some(50_000_000));
    assert_eq!(parsed.message(), Some("Pay?now"));
    let req_noval = format!("bitcoin:{MAIN_ADDR}?req-foo");
    assert_eq!(
        parse_main(&req_noval),
        Err(WalletError::UnknownRequiredParam)
    );
    for bad in ["foo=1&foo=2", "amount"] {
        let uri = format!("bitcoin:{MAIN_ADDR}?{bad}");
        assert_eq!(parse_main(&uri), Err(WalletError::InvalidUri), "{bad}");
    }
}

#[test]
fn bip21_enforces_encoded_length_cap_on_parse_and_new() {
    let slashes = "/".repeat(3_000);
    let raw = format!("bitcoin:{MAIN_ADDR}?label={slashes}");
    assert!(raw.len() <= MAX_BIP21_LEN);
    assert_eq!(parse_main(&raw), Err(WalletError::InvalidUri));
    let addr = Address::from_str(MAIN_ADDR).unwrap().assume_checked();
    let constructed = Bip21Uri::new(WalletNetwork::Main, addr, None, Some(slashes), None);
    assert_eq!(constructed, Err(WalletError::InvalidUri));
}

#[test]
fn bip21_debug_omits_address_label_and_message() {
    let raw = format!("bitcoin:{MAIN_ADDR}?amount=0.1&label=SecretVaultLabel&message=PrivateMemo");
    let blob = format!("{:?}", parse_main(&raw).unwrap());
    for secret in [MAIN_ADDR, "SecretVaultLabel", "PrivateMemo"] {
        assert!(!blob.contains(secret), "Debug leaked {secret}");
    }
}

#[test]
fn query_refuses_unescaped_characters_and_keeps_encoded_ones() {
    for bad in [
        "label=A=B",
        "message=Café",
        "label=a\"b",
        "label=a<b>",
        "ext=a=b",
        "ex[t]=1",
        "label=a\\b",
    ] {
        let uri = format!("bitcoin:{MAIN_ADDR}?{bad}");
        assert_eq!(parse_main(&uri), Err(WalletError::InvalidUri), "{bad}");
    }
    let good = format!("bitcoin:{MAIN_ADDR}?label=A%3DB&message=Caf%C3%A9!$'()*+,;:@/?");
    let uri = parse_main(&good).unwrap();
    assert_eq!(
        (uri.label(), uri.message()),
        (Some("A=B"), Some("Café!$'()*+,;:@/?"))
    );
    assert_eq!(parse_main(&uri.encode()).unwrap(), uri);
}

#[test]
fn bip21_amounts_accept_every_spelling_of_the_grammar() {
    for (amount, sats) in [
        ("00.50", 50_000_000),
        (".5", 50_000_000),
        ("5.", 500_000_000),
        ("000.5000", 50_000_000),
        ("0.500000000000", 50_000_000),
        ("0", 0),
        ("007", 700_000_000),
        ("0.00000001", 1),
    ] {
        let uri = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount={amount}")).unwrap();
        assert_eq!(uri.amount_sats(), Some(sats), "{amount}");
    }
    for bad in ["", ".", "1.2.3", "0.123456789", "+1", "1e3", "0x10"] {
        let uri = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount={bad}"));
        assert_eq!(uri.err(), Some(WalletError::InvalidAmount), "{bad}");
    }
    let canonical = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount=00.50")).unwrap();
    assert_eq!(
        canonical.encode(),
        format!("bitcoin:{MAIN_ADDR}?amount=0.5")
    );
}

#[test]
fn bip21_amounts_are_percent_decoded_before_parsing() {
    for amount in ["0%2E5", "%30.5", "0.%35"] {
        let uri = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount={amount}")).unwrap();
        assert_eq!(uri.amount_sats(), Some(50_000_000), "{amount}");
    }
    let bad = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount=0%2B5"));
    assert_eq!(bad.err(), Some(WalletError::InvalidAmount));
}

#[test]
fn bip21_skips_empty_query_components() {
    for query in ["", "&", "amount=.5&", "&&amount=.5", "amount=.5&&label=Tea"] {
        let uri = parse_main(&format!("bitcoin:{MAIN_ADDR}?{query}"));
        assert!(uri.is_ok(), "{query:?}");
    }
    let tea = parse_main(&format!("bitcoin:{MAIN_ADDR}?amount=.5&&label=Tea")).unwrap();
    assert_eq!(
        (tea.amount_sats(), tea.label()),
        (Some(50_000_000), Some("Tea"))
    );
    for query in ["=value", "amount=.5&=x"] {
        let uri = parse_main(&format!("bitcoin:{MAIN_ADDR}?{query}"));
        assert_eq!(uri.err(), Some(WalletError::InvalidUri), "{query:?}");
    }
}
