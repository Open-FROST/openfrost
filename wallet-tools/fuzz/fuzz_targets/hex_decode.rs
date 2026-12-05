//! This fuzz target feeds arbitrary UTF-8 text to `ofw_codec::hex::decode` and checks that
//! decoding never panics, halves the input's length, round-trips case-insensitively and reports
//! invalid characters before odd length.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_codec::{hex, CodecError};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    match hex::decode(text) {
        Ok(bytes) => {
            assert_eq!(bytes.len() * 2, text.len());
            assert_eq!(hex::encode(&bytes), text.to_ascii_lowercase());
        }
        Err(CodecError::InvalidChar { at }) => {
            let raw = text.as_bytes();
            assert!(at < raw.len());
            assert!(!raw[at].is_ascii_hexdigit());
            assert!(raw[..at].iter().all(u8::is_ascii_hexdigit));
        }
        Err(CodecError::OddLength) => {
            assert!(!text.len().is_multiple_of(2));
            assert!(text.as_bytes().iter().all(u8::is_ascii_hexdigit));
        }
        Err(CodecError::BadPadding | CodecError::NonZeroTrailingBits) => {
            panic!("hex::decode returned a base64 error");
        }
    }
});
