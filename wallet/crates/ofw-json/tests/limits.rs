//! These tests check that `parse` holds its input to the limits on size, values and depth, and
//! that no depth limit lets a parsed value grow deeper than 256 levels.

#![forbid(unsafe_code)]

use ofw_json::{parse, ErrorKind, JsonError, Limits, Value};

/// This is a stack far smaller than a thread's default of 2 MiB.
const SMALL_STACK: usize = 256 * 1024;

/// This is deeper than any stack holds when each level costs a recursive call.
const DEEP: usize = 100_000;

/// This is the default for `Limits::max_values`.
const DEFAULT_MAX_VALUES: usize = 1 << 20;

/// This is the deepest nesting `parse` accepts, whatever `Limits::max_depth` says.
const DEPTH_CEILING: usize = 256;

fn error(kind: ErrorKind, offset: usize) -> JsonError {
    JsonError { offset, kind }
}

fn refused(input: &[u8]) -> JsonError {
    match parse(input, Limits::default()) {
        Ok(value) => panic!("{input:?} must be refused, but parsed as {value:?}"),
        Err(error) => error,
    }
}

fn depth(max_depth: usize) -> Limits {
    Limits {
        max_depth,
        ..Limits::default()
    }
}

fn values(max_values: usize) -> Limits {
    Limits {
        max_values,
        ..Limits::default()
    }
}

/// This is `levels` arrays, each inside the one before.
fn nested(levels: usize) -> String {
    format!("{}{}", "[".repeat(levels), "]".repeat(levels))
}

/// This is an array of `count` zeros, which holds `count + 1` values.
fn zeros(count: usize) -> String {
    format!("[{}]", vec!["0"; count].join(","))
}

#[test]
fn deep_nesting_is_refused() {
    let arrays = "[".repeat(DEEP);
    assert_eq!(refused(arrays.as_bytes()), error(ErrorKind::TooDeep, 64));
    let objects = r#"{"a":"#.repeat(DEEP);
    assert_eq!(
        refused(objects.as_bytes()),
        error(ErrorKind::TooDeep, 64 * 5)
    );
}

#[test]
fn nesting_at_the_limit_parses() {
    assert!(parse(b"[[[]]]", depth(3)).is_ok());
    assert!(parse(br#"{"a":{"b":[1]}}"#, depth(3)).is_ok());
    assert_eq!(
        parse(b"[[[[]]]]", depth(3)),
        Err(error(ErrorKind::TooDeep, 3))
    );
    assert_eq!(parse(b"7", depth(0)), Ok(Value::Number(7u64.into())));
    assert_eq!(parse(b"{}", depth(0)), Err(error(ErrorKind::TooDeep, 0)));
    let deepest = format!("{}{}", "[".repeat(64), "]".repeat(64));
    assert!(parse(deepest.as_bytes(), Limits::default()).is_ok());
}

#[test]
fn deep_input_stops_at_the_ceiling_on_a_small_stack() {
    let input = "[".repeat(DEEP);
    let limits = depth(usize::MAX);
    let result = std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(move || parse(input.as_bytes(), limits))
        .expect("the thread starts")
        .join()
        .expect("the parser doesn't panic");
    assert_eq!(result, Err(error(ErrorKind::TooDeep, DEPTH_CEILING)));
}

#[test]
fn a_depth_limit_above_256_acts_as_256() {
    let too_deep = error(ErrorKind::TooDeep, DEPTH_CEILING);
    let unlimited = depth(usize::MAX);
    assert_eq!(parse(nested(300).as_bytes(), unlimited), Err(too_deep));
    assert_eq!(parse(nested(257).as_bytes(), depth(257)), Err(too_deep));
    // The deepest value parses, and prints, compares, clones and drops on this test's thread.
    let deepest = nested(DEPTH_CEILING);
    let value = parse(deepest.as_bytes(), unlimited).expect("256 levels parse");
    assert_eq!(value.to_string(), deepest);
    assert_eq!(value.clone(), value);
    drop(value);
}

#[test]
fn input_over_the_size_limit_is_refused_before_parsing() {
    let limits = Limits {
        max_bytes: 4,
        ..Limits::default()
    };
    assert!(parse(b"[10]", limits).is_ok());
    assert_eq!(parse(b"[100]", limits), Err(error(ErrorKind::TooLarge, 4)));
    // Bytes that aren't JSON give the size error, so the length is checked first.
    assert_eq!(
        parse(&[0xff; 5], limits),
        Err(error(ErrorKind::TooLarge, 4))
    );
    assert_eq!(parse(b"[[[[[", depth(1)), Err(error(ErrorKind::TooDeep, 1)));
    let tiny = Limits {
        max_bytes: 4,
        max_depth: 1,
        ..Limits::default()
    };
    assert_eq!(parse(b"[[[[[", tiny), Err(error(ErrorKind::TooLarge, 4)));
}

#[test]
fn values_at_the_limit_parse() {
    // The array and its nine zeros make ten values.
    assert!(parse(zeros(9).as_bytes(), values(10)).is_ok());
    // The tenth zero, at byte 19, is the eleventh value.
    let over = parse(zeros(10).as_bytes(), values(10));
    assert_eq!(over, Err(error(ErrorKind::TooLarge, 19)));
}

#[test]
fn every_level_of_nesting_counts_and_keys_do_not() {
    assert!(parse(b"[[[]]]", values(3)).is_ok());
    assert_eq!(
        parse(b"[[[]]]", values(2)),
        Err(error(ErrorKind::TooLarge, 2))
    );
    // Three objects, an array, 1 and null make six values. The keys add none.
    let nested = br#"{"a":{"b":[1,{"c":null}]}}"#;
    assert!(parse(nested, values(6)).is_ok());
    assert_eq!(
        parse(nested, values(5)),
        Err(error(ErrorKind::TooLarge, 18))
    );
    let flat = br#"{"a":1,"b":2}"#;
    assert!(parse(flat, values(3)).is_ok());
    assert_eq!(parse(flat, values(2)), Err(error(ErrorKind::TooLarge, 11)));
}

#[test]
fn the_value_past_the_limit_fails_before_it_is_read() {
    // The fourth value isn't JSON, but the count refuses the value before the parser reads it.
    assert_eq!(
        parse(b"[0,0,x", values(3)),
        Err(error(ErrorKind::TooLarge, 5))
    );
    assert_eq!(
        parse(b"[0,0,x", values(4)),
        Err(error(ErrorKind::Syntax, 5))
    );
    // The value past the limit may start at the input's end.
    assert_eq!(parse(b"[", values(1)), Err(error(ErrorKind::TooLarge, 1)));
}

#[test]
fn the_default_limits_are_16_mib_2_to_the_20_values_and_64_levels() {
    assert_eq!(
        Limits::default(),
        Limits {
            max_bytes: 16 * 1024 * 1024,
            max_values: DEFAULT_MAX_VALUES,
            max_depth: 64,
        }
    );
    let at_limit = zeros(DEFAULT_MAX_VALUES - 1);
    assert!(parse(at_limit.as_bytes(), Limits::default()).is_ok());
    let over = zeros(DEFAULT_MAX_VALUES);
    let refused = parse(over.as_bytes(), Limits::default());
    assert_eq!(
        refused.map(drop).map_err(|error| error.kind),
        Err(ErrorKind::TooLarge)
    );
}

#[test]
fn decoded_text_takes_no_more_room_than_its_raw_text() {
    // A plain run, then an escape. Growing the run's buffer for the escape would double it.
    let raw = format!(r"{}\n", "a".repeat(64));
    let input = format!(r#"{{"{raw}":"{raw}"}}"#);
    let Ok(Value::Object(members)) = parse(input.as_bytes(), Limits::default()) else {
        panic!("{input} must parse as an object");
    };
    let Some((key, Value::String(text))) = members.first() else {
        panic!("{input} must hold one string member");
    };
    for decoded in [key, text] {
        assert_eq!(decoded.len(), raw.len() - 1);
        assert!(decoded.capacity() <= raw.len(), "{}", decoded.capacity());
    }
}

#[test]
fn closed_containers_give_back_spare_capacity() {
    // A Vec's first allocation holds four items and doubles on growth, so closing a container
    // must shrink its allocation back to its length.
    for (input, len) in [("[0]", 1), ("[0,0,0,0,0]", 5)] {
        let Ok(Value::Array(items)) = parse(input.as_bytes(), Limits::default()) else {
            panic!("{input} must parse as an array");
        };
        assert_eq!((items.len(), items.capacity()), (len, len), "{input}");
    }
    for (input, len) in [(r#"{"a":0}"#, 1), (r#"{"a":0,"b":0,"c":0,"d":0,"e":0}"#, 5)] {
        let Ok(Value::Object(members)) = parse(input.as_bytes(), Limits::default()) else {
            panic!("{input} must parse as an object");
        };
        assert_eq!((members.len(), members.capacity()), (len, len), "{input}");
    }
}
