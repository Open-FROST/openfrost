//! These tests check the one secret rule. Every string that an input decodes to passes the secret
//! scan before any other check, so `PrivateKeyRefused` wins over every other error.

#![forbid(unsafe_code)]

use ofw_wallet::{
    attach_descriptor_checksum, Bip21Uri, Bip329Type, CardSigner, LabelStore, WalletCard,
    WalletDescriptor, WalletError, WalletNetwork, WALLET_CARD_VERSION,
};

const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const MAIN_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const BIP38_KEY: &str = "6PRVWUbkzzsbcVac2qwfssoUJAN1Xhrg6bNk8J7Nzm5H7kxEbn2Nh2ZoGg";
const SECRETS: [&str; 3] = [MAIN_XPRV, MAIN_WIF, BIP38_KEY];
const MAIN_ADDR: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";
const SIGNET_TR_ADDR: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;
const REFUSED: Option<WalletError> = Some(WalletError::PrivateKeyRefused);

fn uri_error(uri: &str) -> Option<WalletError> {
    Bip21Uri::parse(uri, NET).err()
}

fn import(jsonl: &str) -> Result<usize, WalletError> {
    LabelStore::new(NET).import_jsonl(jsonl)
}

fn card() -> WalletCard {
    let body = format!("tr([73c5da0a/86'/0'/0']{MAIN_XPUB}/<0;1>/*)");
    let descriptor = attach_descriptor_checksum(&body).unwrap();
    WalletCard {
        version: WALLET_CARD_VERSION,
        name: "Family".into(),
        network: NET,
        threshold: None,
        descriptor: WalletDescriptor::parse(&descriptor, NET).unwrap(),
        birthday_height: 840_000,
        signers: vec![CardSigner {
            slot: 1,
            name: "Phone".into(),
            kind: "phone".into(),
            manufacturer: "Frostsnap".into(),
            id: "dev-1".into(),
            fingerprint: None,
        }],
        labels: Some(LabelStore::new(NET)),
    }
}

fn card_error(json: &str) -> Option<WalletError> {
    WalletCard::parse_json(json, NET).err()
}

#[test]
fn every_bip21_name_and_value_is_scanned_first() {
    for uri in [
        format!("bitcoin:{MAIN_ADDR}?memo={MAIN_WIF}"),
        format!("bitcoin:{MAIN_ADDR}?Label={MAIN_WIF}"),
        format!("bitcoin:{MAIN_ADDR}?{MAIN_WIF}"),
        format!("bitcoin:{MAIN_ADDR}?amount={MAIN_WIF}"),
        format!("bitcoin:{MAIN_ADDR}?req-{MAIN_WIF}=1"),
        format!("bitcoin:{MAIN_ADDR}?req-pay={BIP38_KEY}"),
        format!("bitcoin:{MAIN_WIF}"),
        format!("bitcoin:{MAIN_XPRV}?amount=1"),
        MAIN_WIF.to_owned(),
    ] {
        assert_eq!(uri_error(&uri), REFUSED, "{uri}");
    }
}

#[test]
fn bip21_secrets_win_over_nul_raw_controls_and_bad_escapes() {
    for uri in [
        format!("bitcoin:{MAIN_ADDR}?label={MAIN_WIF}%00"),
        format!("bitcoin:{MAIN_ADDR}?message={MAIN_WIF}%00"),
        format!("bitcoin:{MAIN_ADDR}?label={MAIN_WIF}\n"),
        format!("bitcoin:{MAIN_ADDR}?label=%35{}", &MAIN_WIF[1..]),
        format!("bitcoin:{MAIN_ADDR}?label=%35{}%zz", &MAIN_WIF[1..]),
        format!("bitcoin:{MAIN_ADDR}?message={MAIN_XPRV} now"),
    ] {
        assert_eq!(uri_error(&uri), REFUSED, "{uri:?}");
    }
    for uri in [
        format!("bitcoin:{MAIN_ADDR}?label=Tea%00"),
        format!("bitcoin:{MAIN_ADDR}?message=Tea%00"),
        format!("bitcoin:{MAIN_ADDR}?memo=%00"),
    ] {
        assert_eq!(uri_error(&uri), Some(WalletError::InvalidUri), "{uri}");
    }
}

#[test]
fn skipped_types_and_unknown_members_are_scanned() {
    for secret in SECRETS {
        for line in [
            format!(r#"{{"type":"spscan","ref":"{secret}","label":"Silent"}}"#),
            format!(r#"{{"type":"spscan","ref":"sp1","label":"{secret}"}}"#),
            format!(r#"{{"type":"xprv","ref":"{MAIN_XPRV}","label":"{MAIN_WIF}"}}"#),
            format!(r#"{{"type":"tx","ref":"{TXID}","label":"Salary","key":"{secret}"}}"#),
            format!(r#"{{"type":"tx","ref":"{TXID}","notes":["a",{{"k":"{secret}"}}]}}"#),
            format!(r#"{{"type":"tx","ref":"{TXID}","{secret}":1}}"#),
        ] {
            assert_eq!(import(&line), Err(WalletError::PrivateKeyRefused), "{line}");
            let json = card().to_json().unwrap();
            let json = json.replace(r#""labels":[]"#, &format!(r#""labels":[{line}]"#));
            assert_eq!(card_error(&json), REFUSED, "{line}");
        }
    }
}

#[test]
fn a_bip329_secret_wins_over_every_other_error() {
    let mut store = LabelStore::new(NET);
    let set = store.set_label(Bip329Type::Addr, MAIN_WIF, None, "Savings");
    assert_eq!(set, Err(WalletError::PrivateKeyRefused));
    let set = store.set_label(Bip329Type::Addr, SIGNET_TR_ADDR, Some("bad"), BIP38_KEY);
    assert_eq!(set, Err(WalletError::PrivateKeyRefused));
    for jsonl in [
        format!(r#"{{"type":"addr","ref":"{SIGNET_TR_ADDR}","label":"{MAIN_WIF}"}}"#),
        format!(r#"{{"type":"addr","ref":"{MAIN_WIF}","label":"Savings"}}"#),
        format!(
            r#"{{"type":"tx","ref":"bad"}}{}{{"type":"tx","ref":"{TXID}","label":"{MAIN_WIF}"}}"#,
            "\n"
        ),
        format!(
            r#"not json{}{{"type":"tx","ref":"{TXID}","label":"{BIP38_KEY}"}}"#,
            "\n"
        ),
        format!(
            r#"{{"type":"tx","ref":"{TXID}","label":"{}"}}"#,
            "a".repeat(70_000) + " " + MAIN_WIF
        ),
    ] {
        assert_eq!(
            import(&jsonl),
            Err(WalletError::PrivateKeyRefused),
            "{jsonl:.80}"
        );
    }
}

#[test]
fn every_card_string_is_scanned_first() {
    let json = card().to_json().unwrap();
    for secret in SECRETS {
        for edited in [
            json.replacen('{', &format!(r#"{{"privkey":"{secret}","#), 1),
            json.replace(r#""slot":1,"#, &format!(r#""slot":1,"seed":"{secret}","#)),
            json.replace(r#""version":1"#, r#""version":9"#)
                .replace(r#""name":"Family""#, &format!(r#""name":"{secret}""#)),
            json.replace(r#""network":"main""#, r#""network":"test""#)
                .replace(r#""id":"dev-1""#, &format!(r#""id":"{secret}""#)),
        ] {
            assert_ne!(edited, json);
            assert_eq!(card_error(&edited), REFUSED, "{edited}");
        }
    }
    let mut bad = card();
    bad.signers[0].manufacturer = "Stra\u{df}e".into();
    bad.signers[0].id = MAIN_WIF.into();
    bad.version = 9;
    assert_eq!(bad.to_json().err(), REFUSED);
}

#[test]
fn a_card_that_does_not_decode_gets_a_raw_scan() {
    for text in [
        MAIN_WIF.to_owned(),
        format!("tr({MAIN_XPRV}/0/*)"),
        format!(r#"{{"name":"{MAIN_WIF}","version":1,"version":1}}"#),
        format!(
            r#"{{"type":"tx","ref":"{TXID}","label":"{BIP38_KEY}"}}{}{{"type":"tx"}}"#,
            "\n"
        ),
        format!("{{\"name\":\"{MAIN_WIF}\n\"}}"),
    ] {
        assert_eq!(card_error(&text), REFUSED, "{text}");
    }
    assert_eq!(card_error("not json"), Some(WalletError::InvalidWalletCard));
    let oversized = format!("{MAIN_WIF} {}", "a".repeat(2 * 1024 * 1024));
    assert_eq!(card_error(&oversized), Some(WalletError::InvalidWalletCard));
}

#[test]
fn edit_decoders_use_the_same_key_check_as_plain_input() {
    for sample in [
        MAIN_WIF.replace('5', "%35"),
        MAIN_WIF.replace('5', "\\u0035"),
        MAIN_XPRV.replacen('x', "%78", 1),
        BIP38_KEY.replacen('P', "\\u0050", 1),
    ] {
        assert_eq!(ofw_wallet::screen_plain_input(&sample), Ok(()));
        let mut refused = false;
        for decode in ofw_wallet::INPUT_DECODERS {
            if let Some(decoded) = decode(&sample) {
                let text = std::str::from_utf8(decoded.as_bytes()).unwrap();
                refused |= ofw_wallet::screen_plain_input(text).err() == REFUSED;
            }
        }
        assert!(refused);
        assert_eq!(ofw_wallet::screen_input(&sample).err(), REFUSED);
    }
}

fn forms(raw: &str) -> Vec<String> {
    ofw_wallet::INPUT_DECODERS
        .iter()
        .filter_map(|decode| {
            decode(raw).map(|s| std::str::from_utf8(s.as_bytes()).unwrap().to_owned())
        })
        .collect()
}

#[test]
fn edit_decoders_consume_complete_json_escapes() {
    for (raw, plain) in [
        (r#"\""#, "\""),
        (r"\\", "\\"),
        (r"\/", "/"),
        (r"\b", "\u{8}"),
        (r"\f", "\u{c}"),
        (r"\n", "\n"),
        (r"\r", "\r"),
        (r"\t", "\t"),
        (r"\u00E9", "é"),
        (r"\u2028", "\u{2028}"),
        (r"\ud83d\uDE03", "😃"),
        (r"\\u0078", r"\u0078"),
    ] {
        assert_eq!(forms(raw), [plain]);
        let prefix = &MAIN_XPRV[..MAIN_XPRV.len() - 1];
        let label = format!(r#"{{"label":"{raw}{prefix}"}}"#);
        if raw != r"\\u0078" {
            assert_eq!(ofw_wallet::screen_input(&label).err(), REFUSED);
        }
    }
}

#[test]
fn edit_decoders_keep_mixed_and_partial_escapes_aligned() {
    assert_eq!(forms(r"%41\u0042"), [r"A\u0042", "%41B", "AB"]);
    let raw = r"%G1\uD800%41\z\uDD00\uZZZZ\n";
    assert_eq!(
        forms(raw),
        [
            r"%G1\uD800A\z\uDD00\uZZZZ\n",
            "%G1\\uD800%41\\z\\uDD00\\uZZZZ\n",
            "%G1\\uD800A\\z\\uDD00\\uZZZZ\n",
        ]
    );
    let split = MAIN_WIF.replace('J', r"\u004a");
    for encoded in [format!(r"\\u00a{split}"), split.replacen('5', "%35", 1)] {
        assert_eq!(ofw_wallet::screen_input(&encoded).err(), REFUSED);
    }
}
