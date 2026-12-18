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
            assert!(encoded.as_ref() == &data[..used]);
        } else {
            assert!(labels && encoded.len() < used);
            check_registration(&data[..used], &encoded);
        }
        let (again, n) = T::decode(&encoded).expect("encoded message decodes");
        assert_eq!(n, encoded.len());
        assert!(again.encode().unwrap().as_ref() == encoded.as_ref());
    }
}

fn check_registration(input: &[u8], encoded: &[u8]) {
    let (message, _) = KeygenLobbyMessage::decode(encoded).unwrap();
    let KeygenLobbyMessage::Register { signers, .. } = message else {
        panic!("only a registration can discard one label");
    };
    assert!(signers.iter().any(Option::is_some));
    let (_, kind_len) = u32::decode(input).unwrap();
    let (_, devices_len) = Vec::<DeviceRegistration>::decode(&input[kind_len..]).unwrap();
    let base = kind_len + devices_len;
    assert_eq!(&encoded[..base], &input[..base]);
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
