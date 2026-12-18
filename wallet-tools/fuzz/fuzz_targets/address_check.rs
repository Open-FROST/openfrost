//! This fuzz target feeds arbitrary text to `ofw_wallet::DerivationState::check_address` for a
//! fixed BIP-86 wallet. It checks that the check never panics and that an owned answer names an
//! index whose script matches the address. It also checks that the derived address at a fuzzed
//! index checks as owned at that index.

#![no_main]
#![forbid(unsafe_code)]

use std::str::FromStr;
use std::sync::OnceLock;

use bitcoin::Address;
use libfuzzer_sys::fuzz_target;
use ofw_wallet::{
    AddressOwnership, DerivationState, KeychainKind, WalletDescriptor, WalletNetwork,
};

/// The BIP-86 account key of the BIP-86 test mnemonic.
const ACCOUNT_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const GAP_LIMIT: u32 = 20;
/// Small, because every extra lookahead step derives one script per keychain.
const MAX_EXTRA_LOOKAHEAD: u32 = 8;

fn state() -> &'static DerivationState {
    static STATE: OnceLock<DerivationState> = OnceLock::new();
    STATE.get_or_init(|| {
        let text = format!("tr([73c5da0a/86'/0'/0']{ACCOUNT_XPUB}/<0;1>/*)");
        let desc = WalletDescriptor::parse(&text, WalletNetwork::Main).expect("fixture parses");
        DerivationState::new(desc, GAP_LIMIT).expect("fixture state")
    })
}

/// Checks that the address at a fuzzed index within the searched range checks as owned at that
/// index.
fn check_derived_address(state: &DerivationState, pick: u8, extra: u32) {
    let keychain = match pick & 1 {
        0 => KeychainKind::External,
        _ => KeychainKind::Internal,
    };
    let searched = state.derived_count(keychain) + extra;
    let index = u32::from(pick >> 1) % searched;
    let address = state
        .address_at(keychain, index)
        .expect("index within the cap");
    let answer = state.check_address(&address.to_string(), extra);
    assert_eq!(answer, Ok(AddressOwnership::Owned { keychain, index }));
}

fuzz_target!(|data: &[u8]| {
    let [lookahead, pick, rest @ ..] = data else {
        return;
    };
    let state = state();
    let extra = u32::from(*lookahead) % (MAX_EXTRA_LOOKAHEAD + 1);
    check_derived_address(state, *pick, extra);
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    if let Ok(AddressOwnership::Owned { keychain, index }) = state.check_address(text, extra) {
        let parsed = Address::from_str(text).expect("an owned address parses");
        let script = state
            .script_at(keychain, index)
            .expect("an owned index derives");
        assert_eq!(parsed.assume_checked().script_pubkey(), script);
    }
});
