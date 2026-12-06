//! This fuzz target splits arbitrary bytes on newlines into UR parts and feeds each part into one
//! `ofw_qr::ur::UrDecoder`. Decoding must never panic, and every completed payload must hold 1 to
//! `MAX_PAYLOAD_LEN` bytes.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_qr::ur::{Received, UrDecoder, MAX_PAYLOAD_LEN};

fuzz_target!(|data: &[u8]| {
    let mut decoder = UrDecoder::new();
    for part in data.split(|&byte| byte == b'\n') {
        if let Ok(Received::Complete(message)) = decoder.receive(part) {
            assert!(!message.payload.is_empty());
            assert!(message.payload.len() <= MAX_PAYLOAD_LEN);
        }
    }
});
