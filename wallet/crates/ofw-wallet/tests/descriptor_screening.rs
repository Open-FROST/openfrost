//! These tests check descriptor input refusals: BIP-32 master key fields, secrets after `#`,
//! paired inputs, and `#` inside a descriptor body.

#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::bip32::{ChildNumber, Xpub};
use ofw_wallet::{
    attach_descriptor_checksum, compute_descriptor_checksum, strip_and_verify_checksum,
    WalletDescriptor, WalletError, WalletNetwork,
};

const NET: WalletNetwork = WalletNetwork::Main;
const MAIN_WIF: &str = "KwDiBf89QgGbjEhKnhXJuH7LrciVrZi3qYjgd9M7rFU73sVHnoWn";
const MAIN_XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
/// BIP-32 test vector 5: zero depth with a non-zero parent fingerprint.
const TV5_PARENT: &str = "xpub661no6RGEX3uJkY4bNnPcw4URcQTrSibUZ4NqJEw5eBkv7ovTwgiT91XX27VbEXGENhYRCf7hyEbWrR3FewATdCEebj6znwMfQkhRYHRLpJ";
/// BIP-32 test vector 5: zero depth with a non-zero child index.
const TV5_INDEX: &str = "xpub661MyMwAuDcm6CRQ5N4qiHKrJ39Xe1R1NyfouMKTTWcguwVcfrZJaNvhpebzGerh7gucBvzEQWRugZDuDXjNDRmXzSZe4c7mnTK97pTvGS8";

#[test]
fn depth_zero_keys_with_parent_fields_are_refused() {
    let parent = Xpub::from_str(TV5_PARENT).unwrap();
    assert_eq!(
        (parent.depth, parent.parent_fingerprint.to_bytes()),
        (0, [1; 4])
    );
    let index = Xpub::from_str(TV5_INDEX).unwrap();
    assert_eq!(
        (index.depth, index.child_number),
        (0, ChildNumber::from(0x0101_0101))
    );
    for key in [TV5_PARENT, TV5_INDEX] {
        let res = WalletDescriptor::parse(&format!("tr({key}/0/*)"), NET);
        assert_eq!(res.err(), Some(WalletError::InvalidDescriptor), "{key}");
    }
}

#[test]
fn secrets_after_a_hash_are_refused() {
    for text in [
        format!("# backup\ntr({MAIN_XPRV}/0/*)"),
        format!("wpkh(#{MAIN_WIF})"),
        format!("tr({MAIN_XPUB}/0/*)#qqqqqqqq {MAIN_WIF}"),
    ] {
        let res = WalletDescriptor::parse(&text, NET);
        assert_eq!(res.err(), Some(WalletError::PrivateKeyRefused), "{text}");
    }
}

#[test]
fn a_bad_external_descriptor_does_not_hide_an_internal_secret() {
    let internal = format!("tr({MAIN_XPRV}/1/*)");
    let res = WalletDescriptor::from_pair("tr(bad)", &internal, NET);
    assert_eq!(res.err(), Some(WalletError::PrivateKeyRefused));
}

#[test]
fn a_body_with_a_hash_gets_no_checksum() {
    let body = "raw(a#b)";
    assert_eq!(
        attach_descriptor_checksum(body),
        Err(WalletError::InvalidDescriptor)
    );
    let checksum = compute_descriptor_checksum(body).unwrap();
    let text = format!("{body}#{checksum}");
    assert_eq!(
        strip_and_verify_checksum(&text),
        Err(WalletError::InvalidChecksum)
    );
}

#[test]
fn a_checksummed_descriptor_still_parses_after_the_full_scan() {
    let text = attach_descriptor_checksum(&format!("tr({MAIN_XPUB}/0/*)")).unwrap();
    assert!(WalletDescriptor::parse(&text, NET).is_ok());
    let pair = WalletDescriptor::from_pair(&text, &format!("tr({MAIN_XPUB}/1/*)"), NET);
    assert!(pair.is_ok());
}
