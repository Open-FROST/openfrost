//! This fuzz target feeds arbitrary UTF-8 to `ofw_wallet::Bip21Uri::parse` across networks. It
//! checks that parsing never panics and that every accepted URI encodes and parses back
//! identically.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{Bip21Uri, WalletNetwork, MAX_BIP21_LEN};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for net in [
        WalletNetwork::Main,
        WalletNetwork::Signet,
        WalletNetwork::Regtest,
    ] {
        let Ok(uri) = Bip21Uri::parse(text, net) else {
            continue;
        };
        assert!(text.len() <= MAX_BIP21_LEN);
        assert_eq!(uri.network(), net);
        let encoded = uri.encode();
        let again = Bip21Uri::parse(&encoded, net).expect("an encoded BIP-21 URI parses back");
        assert_eq!(again, uri);
    }
});
