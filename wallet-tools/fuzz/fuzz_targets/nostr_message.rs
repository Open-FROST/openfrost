//! Check that ignoring extra fields and malformed extensions leaves a
//! stable encoding. Probe the serde-shaped task fields independently too.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr::{message::*, profile::Profile, wire::Wire};

fn check<T: Wire>(data: &[u8]) {
    if let Ok((value, used)) = T::decode(data) {
        assert!(used <= data.len());
        let encoded = value.encode().expect("decoded message fits");
        let (again, n) = T::decode(&encoded).expect("encoded message decodes");
        assert_eq!(n, encoded.len());
        assert_eq!(again.encode().unwrap(), encoded);
    }
}

fuzz_target!(|data: &[u8]| {
    check::<ChannelInitData>(data);
    check::<LobbyChannelMetadata>(data);
    check::<RecoveryChannelMetadata>(data);
    check::<KeygenLobbyMessage>(data);
    check::<KeygenProtocolMessage>(data);
    check::<SigningMessage>(data);
    check::<WireSignTask>(data);
    check::<RecoveryLobbyMessage>(data);
    check::<ReceiveAddressPayload>(data);
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(profile) = Profile::parse(text) {
            assert_eq!(Profile::parse(&profile.json()).unwrap(), profile);
        }
    }
});
