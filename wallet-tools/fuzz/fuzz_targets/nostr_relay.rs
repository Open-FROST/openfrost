//! Parse untrusted relay text and check the boundaries on accepted replies.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr::relay::{Client, Relay, MAX_FRAME};

fuzz_target!(|data: &[u8]| {
    let Ok(message) = Relay::parse(data) else {
        return;
    };
    assert!(data.len() <= MAX_FRAME);
    match message {
        Relay::Event(id, event) => {
            assert!(Client::Close(&id).encode().is_ok());
            assert!(Client::Event(&event).encode().unwrap().len() <= MAX_FRAME);
        }
        Relay::Eose(id, _) | Relay::Count(id, ..) | Relay::Closed(id, _) => {
            assert!(Client::Close(&id).encode().is_ok());
        }
        _ => {}
    }
});
