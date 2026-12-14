#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::bip32::{DerivationPath, Xpriv, Xpub};
use bitcoin::secp256k1::Secp256k1;
use ofw_wallet::{
    AddressOwnership, DerivationState, KeychainKind, WalletDescriptor, WalletError, WalletNetwork,
    MAX_DERIVED_PER_KEYCHAIN,
};

const BIP86_MASTER_XPRV: &str = "xprv9s21ZrQH143K3GJpoapnV8SFfukcVBSfeCficPSGfubmSFDxo1kuHnLisriDvSnRRuL2Qrg5ggqHKNVpxR86QEC8w35uxmGoggxtQTPvfUu";
const BIP86_ACCOUNT_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

fn testnet_tpub() -> String {
    let secp = Secp256k1::new();
    let master = Xpriv::from_str(BIP86_MASTER_XPRV).unwrap();
    let mut xpriv = master
        .derive_priv(&secp, &DerivationPath::from_str("m/86'/0'/0'").unwrap())
        .unwrap();
    xpriv.network = bitcoin::NetworkKind::Test;
    Xpub::from_priv(&secp, &xpriv).to_string()
}

fn main_state() -> (WalletDescriptor, DerivationState) {
    let raw = format!("tr([73c5da0a/86h/0h/0h]{BIP86_ACCOUNT_XPUB}/<0;1>/*)");
    let desc = WalletDescriptor::parse(&raw, WalletNetwork::Main).unwrap();
    let state = DerivationState::new(desc.clone(), 20).unwrap();
    (desc, state)
}

#[test]
fn gap_limit_expansion_cap_and_redacted_debug_hold() {
    let (desc, mut state) = main_state();
    assert_eq!(format!("{desc:?}"), "WalletDescriptor(..)");
    assert!(!format!("{desc:?}").contains(BIP86_ACCOUNT_XPUB));
    assert_eq!(state.derived_count(KeychainKind::External), 20);
    let added = state.mark_used(KeychainKind::External, 19).unwrap();
    assert_eq!(
        (added.len(), state.derived_count(KeychainKind::External)),
        (20, 40)
    );
    let addr0 = state
        .address_at(KeychainKind::External, 0)
        .unwrap()
        .to_string();
    let dbg = format!("{state:?}");
    assert!(!dbg.contains(&addr0) && !dbg.contains(BIP86_ACCOUNT_XPUB));
    assert_eq!(
        state.mark_used(KeychainKind::External, MAX_DERIVED_PER_KEYCHAIN),
        Err(WalletError::DerivationLimitReached)
    );
}

fn addr_str(state: &DerivationState, kc: KeychainKind, idx: u32) -> String {
    state.address_at(kc, idx).unwrap().to_string()
}

#[test]
fn address_ownership_checks_cached_and_extra_lookahead() {
    let (_, mut state) = main_state();
    state.mark_used(KeychainKind::External, 19).unwrap();
    let a0 = addr_str(&state, KeychainKind::External, 0);
    let c0 = addr_str(&state, KeychainKind::Internal, 0);
    let a55 = addr_str(&state, KeychainKind::External, 55);
    let owned = |keychain, index| AddressOwnership::Owned { keychain, index };
    assert_eq!(
        state.check_address(&a0, 0).unwrap(),
        owned(KeychainKind::External, 0)
    );
    assert_eq!(
        state.check_address(&c0, 0).unwrap(),
        owned(KeychainKind::Internal, 0)
    );
    assert_eq!(
        state.check_address(&a55, 0).unwrap(),
        AddressOwnership::NotOwned
    );
    assert_eq!(
        state.check_address(&a55, 20).unwrap(),
        owned(KeychainKind::External, 55)
    );
}

#[test]
fn address_ownership_checks_wrong_network_and_invalid() {
    let (_, state) = main_state();
    let s_desc = WalletDescriptor::parse(
        &format!("tr({}/0/*)", testnet_tpub()),
        WalletNetwork::Signet,
    )
    .unwrap();
    let s_state = DerivationState::new(s_desc, 1).unwrap();
    let s_addr = addr_str(&s_state, KeychainKind::External, 0);
    assert_eq!(
        state.check_address(&s_addr, 0).unwrap(),
        AddressOwnership::WrongNetwork
    );
    assert_eq!(
        state.check_address("not-an-address", 0),
        Err(WalletError::InvalidAddress)
    );
}

fn static_state() -> DerivationState {
    let secp = Secp256k1::new();
    let master = Xpriv::from_str(BIP86_MASTER_XPRV).unwrap();
    let xonly = Xpub::from_priv(&secp, &master).to_x_only_pub();
    let desc = WalletDescriptor::parse(&format!("tr({xonly})"), WalletNetwork::Main).unwrap();
    DerivationState::new(desc, 20).unwrap()
}

#[test]
fn a_static_descriptor_reveals_its_one_address_once() {
    let ext = KeychainKind::External;
    let mut state = static_state();
    let (index, address, _) = state.reveal_next(ext).unwrap();
    assert_eq!((index, address), (0, state.address_at(ext, 0).unwrap()));
    assert_eq!(
        state.reveal_next(ext).err(),
        Some(WalletError::DerivationLimitReached)
    );
    assert_eq!(state.highest_revealed(ext), Some(0));
    let mut used_first = static_state();
    used_first.mark_used(ext, 0).unwrap();
    assert_eq!(
        used_first.reveal_next(ext).err(),
        Some(WalletError::DerivationLimitReached)
    );
    assert_eq!(used_first.highest_revealed(ext), None);
}
