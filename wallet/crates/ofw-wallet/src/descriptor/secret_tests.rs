//! Unit tests for the bounded secret-key scanner.

use bitcoin::base58;

use super::{
    contains_secret_key_material, prefixed_window, wif_window_len, BIP38_LEN, BIP38_VERSIONS,
    XPRV_LEN, XPRV_PREFIXES, XPRV_VERSIONS,
};

const MAIN_WIF: &str = "KwDiBf89QgGbjEhKnhXJuH7LrciVrZi3qYjgd9M7rFU73sVHnoWn";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

#[test]
fn decoy_windows_never_hide_a_later_secret() {
    let flood = "K".repeat(60_000);
    for text in [
        format!("{flood}{MAIN_WIF}"),
        format!("{flood} {MAIN_WIF}"),
        format!("{flood}{MAIN_XPRV}"),
        format!("{}{MAIN_WIF}", "Kw".repeat(30_000)),
    ] {
        assert!(contains_secret_key_material(&text));
    }
}

#[test]
fn an_exhausted_budget_fails_closed() {
    assert!(contains_secret_key_material(&"Kw".repeat(30_000)));
    let decoy_xprv = format!("a{}", &MAIN_XPRV[..110]);
    assert!(contains_secret_key_material(&decoy_xprv.repeat(300)));
}

#[test]
fn public_text_without_wif_prefixes_passes() {
    for text in [
        "K".repeat(60_000),
        "5".repeat(60_000),
        format!("tr({MAIN_XPUB}/<0;1>/*) "),
        "bc1p5cyxnuxmetprvuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr".to_owned(),
        "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b".to_owned(),
    ] {
        assert!(!contains_secret_key_material(&text));
    }
}

/// Every payload of a WIF kind lies between the all-zero and all-0xff bodies after its version.
#[test]
fn wif_prefix_table_covers_every_wif_payload() {
    for (version, payload_len, text_len) in [
        (0x80, 37, 51),
        (0x80, 38, 52),
        (0xef, 37, 51),
        (0xef, 38, 52),
    ] {
        for fill in [0x00, 0xff] {
            let mut payload = vec![fill; payload_len];
            payload[0] = version;
            let text = base58::encode(&payload);
            assert_eq!(text.len(), text_len);
            assert_eq!(wif_window_len(text.as_bytes()), Some(text_len));
        }
    }
}

#[test]
fn every_xprv_version_encodes_to_its_prefix_and_length() {
    for (version, prefix) in XPRV_VERSIONS.iter().zip(XPRV_PREFIXES) {
        for fill in [0x00, 0xff] {
            let mut payload = vec![fill; 82];
            payload[..4].copy_from_slice(version);
            let text = base58::encode(&payload);
            assert_eq!((text.len(), &text[..4]), (XPRV_LEN, prefix));
        }
    }
}

/// BIP-38 test vectors without EC multiplication, uncompressed and compressed, then one with EC
/// multiplication.
const BIP38_KEYS: [&str; 3] = [
    "6PRVWUbkzzsbcVac2qwfssoUJAN1Xhrg6bNk8J7Nzm5H7kxEbn2Nh2ZoGg",
    "6PYNKZ1EAgYgmQfmNVamxyXVWHzK5s6DGhwP4J5o44cvXdoY7sRzhtpUeo",
    "6PfQu77ygVyJLZjfvMLyhLMQbYnu5uguoJJ4kMCLqWwPEdfpwANVS76gTX",
];

#[test]
fn bip38_keys_are_refused_alone_and_glued() {
    for key in BIP38_KEYS {
        for text in [
            key.to_owned(),
            format!("backup:{key}"),
            format!("abc{key}xyz"),
        ] {
            assert!(contains_secret_key_material(&text), "{text}");
        }
    }
    let broken = BIP38_KEYS[0].replace("ZoGg", "ZoGh");
    assert!(!contains_secret_key_material(&broken));
}

/// Each BIP-38 flag byte gives keys between the all-zero and all-0xff bodies after the flag byte.
#[test]
fn every_bip38_version_and_flag_encodes_to_the_6p_prefix() {
    let flags: [(usize, &[u8]); 2] = [(0, &[0xc0, 0xe0]), (1, &[0x00, 0x04, 0x20, 0x24])];
    for (version, flag_bytes) in flags {
        for &flag in flag_bytes {
            for fill in [0x00, 0xff] {
                let mut payload = vec![fill; 39];
                payload[..2].copy_from_slice(&BIP38_VERSIONS[version]);
                payload[2] = flag;
                let text = base58::encode_check(&payload);
                assert_eq!((text.len(), &text[..2]), (BIP38_LEN, "6P"));
                let window = prefixed_window(text.as_bytes()).map(|(len, _)| len);
                assert_eq!(window, Some(BIP38_LEN));
            }
        }
    }
}
