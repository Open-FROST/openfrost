//! Feed both platforms' serial descriptor parsers directly, without opening any paths.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_serial::fuzzing::{attribute, callout, tty_name, usb_id};

const MAX_TEXT: usize = 255;
const ID_WIDTH: usize = 4;

fuzz_target!(|data: &[u8]| {
    if let Some(value) = attribute(data, MAX_TEXT) {
        assert!((1..=MAX_TEXT).contains(&value.len()));
        assert_eq!(value.as_bytes(), data.strip_suffix(b"\n").unwrap_or(data));
        assert!(!value.chars().any(char::is_control));
    }
    if let Some(value) = attribute(data, ID_WIDTH) {
        check_id(value);
    }
    if let Ok(value) = std::str::from_utf8(data) {
        check_names(value);
        check_id(value);
    }
});

fn check_id(value: &str) {
    if let Some(id) = usb_id(value) {
        assert!(value.eq_ignore_ascii_case(&format!("{id:04x}")));
    } else {
        assert!(value.len() != ID_WIDTH || !value.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

fn check_names(value: &str) {
    if let Some(path) = callout(value) {
        let suffix = path.strip_prefix("/dev/cu.").expect("callout prefix");
        assert!(!suffix.is_empty() && !suffix.contains('/'));
        assert!(path.len() <= MAX_TEXT && !path.chars().any(char::is_control));
    }
    if let Some(name) = tty_name(value) {
        let suffix = name
            .strip_prefix("ttyACM")
            .or_else(|| name.strip_prefix("ttyUSB"))
            .expect("tty prefix");
        assert!((1..=10).contains(&suffix.len()));
        assert!(suffix.bytes().all(|b| b.is_ascii_digit()));
    }
}
