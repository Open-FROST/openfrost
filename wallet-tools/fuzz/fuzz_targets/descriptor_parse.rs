//! This fuzz target feeds arbitrary UTF-8 to `ofw_wallet::WalletDescriptor::parse` across
//! networks. It checks that parsing never panics, that every accepted descriptor round-trips
//! canonically, and that `Debug` output stays redacted.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{WalletDescriptor, WalletNetwork};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for net in [
        WalletNetwork::Main,
        WalletNetwork::Signet,
        WalletNetwork::Regtest,
    ] {
        let Ok(desc) = WalletDescriptor::parse(text, net) else {
            continue;
        };
        assert_eq!(desc.network(), net);
        assert_eq!(format!("{desc:?}"), "WalletDescriptor(..)");
        let canonical = desc.to_canonical_string();
        let again =
            WalletDescriptor::parse(&canonical, net).expect("a canonical descriptor parses back");
        assert_eq!(again, desc);
    }
});
