//! This fuzz target feeds arbitrary bytes to `ofw_json::parse`, once with default limits and once
//! with limits that the first three input bytes choose: two little-endian bytes for `max_values`,
//! then one byte for `max_depth`, where a set top bit asks for `usize::MAX`. The rest of the input
//! is the JSON. The target checks that parsing never panics and reports valid error offsets. It
//! checks that an accepted value holds no more values and no more depth than the limits allow,
//! and never deeper than 256 levels. It checks that `TooDeep` comes at the bracket that passes
//! the depth limit, and that every accepted value prints no longer than its input and parses back
//! within the same limits.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_json::{parse, ErrorKind, JsonError, Limits, Value};

/// The first input bytes choose the limits for the second parse.
const LIMIT_BYTES: usize = 3;
/// A depth byte with this bit set asks for `usize::MAX`, which `parse` caps.
const UNLIMITED_DEPTH: u8 = 0x80;
/// `parse` never nests deeper than this, whatever the depth limit says.
const DEPTH_CEILING: usize = 256;

/// `limits` reads the limits from the first input bytes.
fn limits(bytes: &[u8; LIMIT_BYTES]) -> Limits {
    let [values_low, values_high, depth] = *bytes;
    let max_depth = match depth & UNLIMITED_DEPTH {
        0 => usize::from(depth),
        _ => usize::MAX,
    };
    Limits {
        max_values: usize::from(u16::from_le_bytes([values_low, values_high])),
        max_depth,
        ..Limits::default()
    }
}

/// `shape` gives how many values `value` holds, itself included, and how deep it nests. A lone
/// number or string has depth 0, and `[]` has depth 1. It walks the value with its own stack.
fn shape(value: &Value) -> (usize, usize) {
    let (mut count, mut deepest) = (0, 0);
    let mut pending = vec![(value, 0)];
    while let Some((value, outside)) = pending.pop() {
        count += 1;
        let inside = outside + 1;
        match value {
            Value::Array(items) => pending.extend(items.iter().map(|item| (item, inside))),
            Value::Object(members) => pending.extend(members.iter().map(|(_, v)| (v, inside))),
            _ => continue,
        }
        deepest = deepest.max(inside);
    }
    (count, deepest)
}

/// `depth_at` gives how many arrays and objects are open at the end of `json`, a prefix that
/// `parse` has read without error.
fn depth_at(json: &[u8]) -> usize {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for &byte in json {
        match (in_string, escaped, byte) {
            (true, true, _) => escaped = false,
            (true, false, b'\\') => escaped = true,
            (true, false, b'"') => in_string = false,
            (true, ..) => {}
            (false, _, b'"') => in_string = true,
            (false, _, b'[' | b'{') => depth += 1,
            (false, _, b']' | b'}') => depth = depth.saturating_sub(1),
            (false, ..) => {}
        }
    }
    depth
}

/// `check` parses `json` under `limits`, and checks the result.
fn check(json: &[u8], limits: Limits) {
    match parse(json, limits) {
        Ok(value) => check_accepted(json, &value, limits),
        Err(error) => check_refused(json, error, limits),
    }
}

/// `check_accepted` checks that a value fits the limits, prints no longer than its input, and
/// parses back from its printed text within the same limits.
fn check_accepted(json: &[u8], value: &Value, limits: Limits) {
    assert!(json.len() <= limits.max_bytes);
    let (values, depth) = shape(value);
    assert!(
        values <= limits.max_values,
        "{values} values, over the limit"
    );
    let deepest = limits.max_depth.min(DEPTH_CEILING);
    assert!(depth <= deepest, "{depth} levels deep, over {deepest}");
    let printed = value.to_string();
    assert!(
        printed.len() <= json.len(),
        "the value prints longer than its input"
    );
    let reparsed = parse(printed.as_bytes(), limits).expect("printed JSON must parse back");
    assert_eq!(&reparsed, value);
}

/// `check_refused` checks that an error's offset points where its kind says.
fn check_refused(json: &[u8], error: JsonError, limits: Limits) {
    let JsonError { offset, kind } = error;
    let checked_length = kind == ErrorKind::TooLarge || json.len() <= limits.max_bytes;
    assert!(checked_length, "the length is checked before anything else");
    match kind {
        ErrorKind::TooLarge => check_too_large(json, offset, limits),
        ErrorKind::InvalidUtf8 => {
            let utf8 = std::str::from_utf8(json).expect_err("InvalidUtf8 on valid UTF-8");
            assert_eq!(offset, utf8.valid_up_to());
        }
        // The bracket or brace at the offset opens one level more than the limit allows.
        ErrorKind::TooDeep => {
            assert!(matches!(json.get(offset), Some(b'[' | b'{')));
            let deepest = limits.max_depth.min(DEPTH_CEILING);
            assert_eq!(depth_at(&json[..offset]), deepest);
        }
        ErrorKind::DuplicateKey | ErrorKind::LoneSurrogate | ErrorKind::TrailingData => {
            assert!(offset < json.len());
        }
        ErrorKind::Syntax => assert!(offset <= json.len()),
    }
}

/// `check_too_large` checks a `TooLarge` error, for input over the size limit or with too many
/// values.
fn check_too_large(json: &[u8], offset: usize, limits: Limits) {
    if json.len() > limits.max_bytes {
        assert_eq!(offset, limits.max_bytes);
        return;
    }
    // Each value within the limit takes at least one byte, and the value past the limit may
    // start at the input's end.
    assert!(json.len() >= limits.max_values);
    assert!(offset <= json.len());
}

fuzz_target!(|data: &[u8]| {
    if let Some((limit_bytes, json)) = data.split_first_chunk::<LIMIT_BYTES>() {
        check(json, Limits::default());
        check(json, limits(limit_bytes));
    }
});
