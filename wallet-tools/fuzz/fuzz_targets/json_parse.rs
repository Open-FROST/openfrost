//! This fuzz target feeds arbitrary bytes to `ofw_json::parse` with default limits and checks that
//! parsing never panics, reports valid error offsets and round-trips every accepted value through
//! printing and parsing.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_json::{parse, ErrorKind, Limits};

fuzz_target!(|data: &[u8]| {
    let limits = Limits::default();

    match parse(data, limits) {
        Ok(value) => {
            assert!(data.len() <= limits.max_bytes);
            let printed = value.to_string();
            let reparse_limits = Limits {
                max_bytes: limits.max_bytes.max(printed.len()),
                ..limits
            };
            let reparsed =
                parse(printed.as_bytes(), reparse_limits).expect("printed JSON must parse back");
            assert_eq!(reparsed, value);
        }
        Err(error) => match error.kind {
            ErrorKind::TooLarge => {
                assert!(data.len() > limits.max_bytes);
                assert_eq!(error.offset, limits.max_bytes);
            }
            ErrorKind::InvalidUtf8 => {
                assert!(data.len() <= limits.max_bytes);
                let utf8 = std::str::from_utf8(data)
                    .expect_err("parse returned InvalidUtf8 on valid UTF-8");
                assert_eq!(error.offset, utf8.valid_up_to());
            }
            ErrorKind::TooDeep
            | ErrorKind::DuplicateKey
            | ErrorKind::LoneSurrogate
            | ErrorKind::TrailingData => {
                assert!(data.len() <= limits.max_bytes);
                assert!(error.offset < data.len());
            }
            ErrorKind::Syntax => {
                assert!(data.len() <= limits.max_bytes);
                assert!(error.offset <= data.len());
            }
        },
    }
});
