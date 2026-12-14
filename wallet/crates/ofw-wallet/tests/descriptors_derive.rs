#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::bip32::{DerivationPath, Xpriv, Xpub};
use bitcoin::secp256k1::Secp256k1;
use bitcoin::Address;
use ofw_wallet::{
    attach_descriptor_checksum, compute_descriptor_checksum, strip_and_verify_checksum,
    DerivationState, KeychainKind, ScriptKind, WalletDescriptor, WalletError, WalletNetwork,
    DEFAULT_GAP_LIMIT,
};

const BIP86_MASTER_XPRV: &str = "xprv9s21ZrQH143K3GJpoapnV8SFfukcVBSfeCficPSGfubmSFDxo1kuHnLisriDvSnRRuL2Qrg5ggqHKNVpxR86QEC8w35uxmGoggxtQTPvfUu";
const BIP86_ACCOUNT_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const BIP86_RECV_0: &str = "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr";

fn bip86_account_xpriv() -> Xpriv {
    let secp = Secp256k1::new();
    let master = Xpriv::from_str(BIP86_MASTER_XPRV).unwrap();
    let path = DerivationPath::from_str("m/86'/0'/0'").unwrap();
    master.derive_priv(&secp, &path).unwrap()
}

fn derive_p2tr(acct: &Xpriv, sub: &str) -> String {
    let secp = Secp256k1::new();
    let child = acct
        .derive_priv(&secp, &DerivationPath::from_str(sub).unwrap())
        .unwrap();
    let xonly = child.to_keypair(&secp).x_only_public_key().0;
    Address::p2tr(&secp, xonly, None, bitcoin::Network::Bitcoin).to_string()
}

fn testnet_tpub() -> String {
    let secp = Secp256k1::new();
    let mut xpriv = bip86_account_xpriv();
    xpriv.network = bitcoin::NetworkKind::Test;
    Xpub::from_priv(&secp, &xpriv).to_string()
}

fn addr_at(state: &DerivationState, kc: KeychainKind, idx: u32) -> String {
    state.address_at(kc, idx).unwrap().to_string()
}

#[test]
fn bip380_checksum_matches_known_vectors_and_rejects_tampering() {
    assert_eq!(
        compute_descriptor_checksum("raw(deadbeef)").unwrap(),
        "89f8spxm"
    );
    let body = format!("tr([73c5da0a/86'/0'/0']{BIP86_ACCOUNT_XPUB}/<0;1>/*)");
    let with_cs = attach_descriptor_checksum(&body).unwrap();
    assert_eq!(
        strip_and_verify_checksum(&with_cs).unwrap(),
        (body.as_str(), true)
    );
    assert_eq!(
        strip_and_verify_checksum(&body).unwrap(),
        (body.as_str(), false)
    );
    let mut bad = with_cs.clone();
    bad.pop();
    bad.push(if with_cs.ends_with('q') { 'p' } else { 'q' });
    for s in [bad, format!("{body}#short"), format!("{with_cs}#qqqqqqqq")] {
        assert_eq!(
            strip_and_verify_checksum(&s),
            Err(WalletError::InvalidChecksum)
        );
    }
}

#[test]
fn bip86_official_vectors_derive_exact_receive_and_change_addresses() {
    let secp = Secp256k1::new();
    let acct = bip86_account_xpriv();
    assert_eq!(
        Xpub::from_priv(&secp, &acct).to_string(),
        BIP86_ACCOUNT_XPUB
    );
    let body = format!("tr([73c5da0a/86'/0'/0']{BIP86_ACCOUNT_XPUB}/<0;1>/*)");
    let desc_str = attach_descriptor_checksum(&body).unwrap();
    let desc = WalletDescriptor::parse(&desc_str, WalletNetwork::Main).unwrap();
    assert_eq!(
        (desc.network(), desc.script_kind()),
        (WalletNetwork::Main, ScriptKind::Tr)
    );
    assert!(desc.is_ranged() && desc.has_internal() && desc.to_canonical_string() == desc_str);
    let state = DerivationState::new(desc, DEFAULT_GAP_LIMIT).unwrap();
    assert_eq!(addr_at(&state, KeychainKind::External, 0), BIP86_RECV_0);
    assert_eq!(
        addr_at(&state, KeychainKind::External, 1),
        derive_p2tr(&acct, "m/0/1")
    );
    assert_eq!(
        addr_at(&state, KeychainKind::Internal, 0),
        derive_p2tr(&acct, "m/1/0")
    );
}

#[test]
fn frostsnap_multipath_pair_import_and_keychain_split_round_trip() {
    let ext_str =
        attach_descriptor_checksum(&format!("tr([deadbeef/0/0]{BIP86_ACCOUNT_XPUB}/0/*)")).unwrap();
    let int_str =
        attach_descriptor_checksum(&format!("tr([deadbeef/0/0]{BIP86_ACCOUNT_XPUB}/1/*)")).unwrap();
    let paired = WalletDescriptor::from_pair(&ext_str, &int_str, WalletNetwork::Main).unwrap();
    let multi_str =
        attach_descriptor_checksum(&format!("tr([deadbeef/0/0]{BIP86_ACCOUNT_XPUB}/<0;1>/*)"))
            .unwrap();
    assert_eq!(paired.to_canonical_string(), multi_str);
    assert_eq!(
        WalletDescriptor::parse(&multi_str, WalletNetwork::Main).unwrap(),
        paired
    );
    let ext = paired.to_keychain_string(KeychainKind::External).unwrap();
    let int = paired.to_keychain_string(KeychainKind::Internal).unwrap();
    assert_eq!(
        (ext.as_str(), int.as_str()),
        (ext_str.as_str(), int_str.as_str())
    );
    assert!(
        strip_and_verify_checksum(&ext).unwrap().1 && strip_and_verify_checksum(&int).unwrap().1
    );
    let single = WalletDescriptor::parse(&ext_str, WalletNetwork::Main).unwrap();
    assert_eq!(
        single.to_keychain_string(KeychainKind::External),
        Some(ext_str)
    );
    assert_eq!(single.to_keychain_string(KeychainKind::Internal), None);
}

#[test]
fn static_tr_descriptor_derives_single_address() {
    let secp = Secp256k1::new();
    let xpub = Xpub::from_priv(&secp, &bip86_account_xpriv());
    let xonly = xpub.to_x_only_pub();
    let tr_str = attach_descriptor_checksum(&format!("tr({xonly})")).unwrap();
    let tr_desc = WalletDescriptor::parse(&tr_str, WalletNetwork::Main).unwrap();
    assert!(!tr_desc.is_ranged() && !tr_desc.has_internal());
    let tr_state = DerivationState::new(tr_desc, 20).unwrap();
    let expected = Address::p2tr(&secp, xonly, None, bitcoin::Network::Bitcoin).to_string();
    assert_eq!(addr_at(&tr_state, KeychainKind::External, 0), expected);
    assert_eq!(
        tr_state.script_at(KeychainKind::External, 1),
        Err(WalletError::DerivationLimitReached)
    );
}

#[test]
fn static_wpkh_descriptor_works_and_rejects_xonly() {
    let secp = Secp256k1::new();
    let xpub = Xpub::from_priv(&secp, &bip86_account_xpriv());
    let wpkh_str = attach_descriptor_checksum(&format!("wpkh({})", xpub.public_key)).unwrap();
    let wpkh_desc = WalletDescriptor::parse(&wpkh_str, WalletNetwork::Main).unwrap();
    assert_eq!(wpkh_desc.script_kind(), ScriptKind::Wpkh);
    let state = DerivationState::new(wpkh_desc, 20).unwrap();
    assert!(addr_at(&state, KeychainKind::External, 0).starts_with("bc1q"));
    let bad = attach_descriptor_checksum(&format!("wpkh({})", xpub.to_x_only_pub())).unwrap();
    assert_eq!(
        WalletDescriptor::parse(&bad, WalletNetwork::Main),
        Err(WalletError::InvalidDescriptor)
    );
}

#[test]
fn private_keys_fail_closed_without_leaking() {
    let wif = "KwDiBf89QgGbjEhKnhXJuH7LrciVrZi3qYjgd9M7rFU73sVHnoWn";
    let secrets = [
        BIP86_MASTER_XPRV.to_owned(),
        format!("tr({BIP86_MASTER_XPRV}/0/*)"),
        format!("tr([73c5da0a/86'/0'/0']{BIP86_MASTER_XPRV}/<0;1>/*)#qqqqqqqq"),
        format!("wpkh({wif})"),
        "tr(tprv8ZgxMBicQKsPd7Uf69XL1XwhmjHopUGep8GuEiJDZmbQz6o58LninorQAfcKZWARbtRtfnLcJ5MQ2AtHcQJCCRUcMRvmDUjyEmNUWwx8UbK/0/*)".to_owned(),
    ];
    for secret in &secrets {
        let err = WalletDescriptor::parse(secret, WalletNetwork::Main).unwrap_err();
        assert_eq!(err, WalletError::PrivateKeyRefused);
        let msg = format!("{err} {err:?}");
        assert!(!msg.contains("xprv") && !msg.contains("tprv") && !msg.contains(wif));
    }
}

#[test]
fn wrong_network_and_hardened_suffix_fail_closed() {
    let tpub = testnet_tpub();
    assert_eq!(
        WalletDescriptor::parse(&format!("tr({tpub}/0/*)"), WalletNetwork::Main),
        Err(WalletError::WrongNetwork)
    );
    assert_eq!(
        WalletDescriptor::parse(
            &format!("tr({BIP86_ACCOUNT_XPUB}/0/*)"),
            WalletNetwork::Signet
        ),
        Err(WalletError::WrongNetwork)
    );
    assert_eq!(
        WalletDescriptor::parse(
            &format!("tr({BIP86_ACCOUNT_XPUB}/0'/*)"),
            WalletNetwork::Main
        ),
        Err(WalletError::InvalidDescriptor)
    );
}

#[test]
fn extended_keys_need_a_wildcard() {
    for text in [
        format!("tr({BIP86_ACCOUNT_XPUB}/0/0)"),
        format!("tr({BIP86_ACCOUNT_XPUB})"),
    ] {
        let res = WalletDescriptor::parse(&text, WalletNetwork::Main);
        assert_eq!(res, Err(WalletError::InvalidDescriptor));
    }
}
