//! This fuzz target feeds arbitrary UTF-8 text to `ofw_codec::base64::decode` and checks that
//! decoding never panics, keeps its output within the input's length, round-trips every accepted
//! text and reports errors in the documented order.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_codec::{base64, CodecError};

/// This returns the 6-bit value of a standard base64 symbol, or `None` for any other byte.
fn symbol_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// This tells whether a byte belongs to the standard base64 alphabet or its `=` padding.
fn is_base64_byte(byte: u8) -> bool {
    byte == b'=' || symbol_value(byte).is_some()
}

/// This splits trailing `=` bytes off and returns the unpadded body and padding count when the
/// text has valid base64 length and padding.
fn split_valid_padding(text: &str) -> Option<(&str, usize)> {
    let body = text.trim_end_matches('=');
    let pad = text.len() - body.len();
    if text.len().is_multiple_of(4) && pad <= 2 && !body.contains('=') {
        Some((body, pad))
    } else {
        None
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    match base64::decode(text) {
        Ok(bytes) => {
            assert!(text.len().is_multiple_of(4));
            assert!(bytes.len() <= text.len());
            assert_eq!(base64::encode(&bytes), text);
        }
        Err(CodecError::InvalidChar { at }) => {
            let raw = text.as_bytes();
            assert!(at < raw.len());
            assert!(!is_base64_byte(raw[at]));
            assert!(raw[..at].iter().copied().all(is_base64_byte));
        }
        Err(CodecError::BadPadding) => {
            assert!(text.as_bytes().iter().copied().all(is_base64_byte));
            assert!(split_valid_padding(text).is_none());
        }
        Err(CodecError::NonZeroTrailingBits) => {
            assert!(text.as_bytes().iter().copied().all(is_base64_byte));
            let Some((body, pad)) = split_valid_padding(text) else {
                panic!("base64::decode returned NonZeroTrailingBits on malformed padding");
            };
            assert!(pad > 0);
            let mask = (1u8 << (pad * 2)) - 1;
            let last = body.as_bytes().last().copied().and_then(symbol_value);
            assert!(last.is_some_and(|value| value & mask != 0));
        }
        Err(CodecError::OddLength) => {
            panic!("base64::decode returned OddLength");
        }
    }
});
