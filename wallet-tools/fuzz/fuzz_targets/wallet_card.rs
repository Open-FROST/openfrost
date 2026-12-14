//! This fuzz target feeds arbitrary UTF-8 to `ofw_wallet::WalletCard::parse_json` across all
//! supported Bitcoin networks. It checks that parsing never panics and that every accepted card
//! re-encodes and parses back identically within `MAX_CARD_BYTES`.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{WalletCard, WalletNetwork, MAX_CARD_BYTES};

const NETWORKS: [WalletNetwork; 5] = [
    WalletNetwork::Main,
    WalletNetwork::Testnet3,
    WalletNetwork::Testnet4,
    WalletNetwork::Signet,
    WalletNetwork::Regtest,
];

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for net in NETWORKS {
        let Ok(card) = WalletCard::parse_json(text, net) else {
            continue;
        };
        let encoded = card.to_json().expect("a parsed wallet card encodes");
        assert!(encoded.len() <= MAX_CARD_BYTES);
        let again = WalletCard::parse_json(&encoded, net).expect("an encoded wallet card parses");
        assert_eq!(again.to_json().expect("a re-parsed card encodes"), encoded);
    }
});
