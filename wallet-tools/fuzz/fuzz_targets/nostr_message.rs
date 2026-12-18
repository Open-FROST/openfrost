//! Check that ignoring extra fields and malformed extensions leaves a
//! stable encoding. Probe the serde-shaped task fields independently too.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr::{message::*, profile::Profile, wire::Wire};

fn check<T: Wire>(data: &[u8], labels: bool) {
    if let Ok((value, used)) = T::decode(data) {
        assert!(used <= data.len());
        let encoded = value.encode().expect("decoded message fits");
        // Only mixed Register labels can normalize inside the consumed prefix.
        if encoded.len() == used {
            assert_eq!(encoded, &data[..used]);
        } else {
            assert!(labels && data.first() == Some(&1) && encoded.len() < used);
            let (_, devices) = Vec::<DeviceRegistration>::decode(&data[1..]).unwrap();
            let base = 1 + devices;
            assert_eq!(&encoded[..base], &data[..base]);
        }
        let (again, n) = T::decode(&encoded).expect("encoded message decodes");
        assert_eq!(n, encoded.len());
        assert_eq!(again.encode().unwrap(), encoded);
    }
}

fuzz_target!(|data: &[u8]| {
    check::<ChannelInitData>(data, false);
    check::<LobbyChannelMetadata>(data, false);
    check::<RecoveryChannelMetadata>(data, false);
    check::<KeygenLobbyMessage>(data, true);
    check::<KeygenProtocolMessage>(data, false);
    check::<SigningMessage>(data, false);
    check::<WireSignTask>(data, false);
    check::<RecoveryLobbyMessage>(data, false);
    check::<ReceiveAddressPayload>(data, false);
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(profile) = Profile::parse(text) {
            assert_eq!(Profile::parse(&profile.json()).unwrap(), profile);
        }
    }
});
