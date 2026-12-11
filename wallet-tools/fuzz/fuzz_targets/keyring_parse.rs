//! This fuzz target feeds arbitrary bytes to `ofw_keyslot::Keyring::parse` for both platforms. It
//! checks that parsing never panics, that every accepted keyring fits the size cap, and that it
//! serializes back to the same bytes and parses again to the same keyring.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_keyslot::{Keyring, Platform, MAX_KEYRING_LEN};

fuzz_target!(|data: &[u8]| {
    for platform in [Platform::Phone, Platform::Desktop] {
        let Ok(keyring) = Keyring::parse(data, platform) else {
            continue;
        };
        assert!(data.len() <= MAX_KEYRING_LEN);
        assert_eq!(keyring.header().platform, platform);
        let bytes = keyring.to_bytes();
        assert_eq!(bytes, data);
        let again = Keyring::parse(&bytes, platform).expect("a serialized keyring parses back");
        assert_eq!(again, keyring);
    }
});
