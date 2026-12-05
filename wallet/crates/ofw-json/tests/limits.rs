//! These tests check that `parse` holds its input to the limits on size and depth, and never
//! recurses while it reads deep input.

#![forbid(unsafe_code)]

use ofw_json::{parse, ErrorKind, JsonError, Limits, Value};

/// This is a stack far too small for a parser that recurses once per level of nesting.
const SMALL_STACK: usize = 256 * 1024;

/// This is deeper than any stack holds when each level costs a recursive call.
const DEEP: usize = 100_000;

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
fn the_parser_never_recurses() {
    let input = "[".repeat(DEEP);
    let limits = depth(DEEP * 10);
    let result = std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(move || parse(input.as_bytes(), limits))
        .expect("the thread starts")
        .join()
        .expect("the parser doesn't panic");
    assert_eq!(result, Err(error(ErrorKind::Syntax, DEEP)));
}

#[test]
fn closing_deep_nesting_never_recurses() {
    let input = format!("{}{}", "[".repeat(DEEP), "]".repeat(DEEP));
    let limits = depth(DEEP);
    let parsed = std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(move || {
            let result = parse(input.as_bytes(), limits);
            let parsed = matches!(result, Ok(Value::Array(_)));
            // Dropping the value recurses once per level, so the test leaks the value instead.
            std::mem::forget(result);
            parsed
        })
        .expect("the thread starts")
        .join()
        .expect("the parser doesn't panic");
    assert!(parsed);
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
    };
    assert_eq!(parse(b"[[[[[", tiny), Err(error(ErrorKind::TooLarge, 4)));
}

#[test]
fn the_default_limits_are_16_mib_and_64_levels() {
    assert_eq!(
        Limits::default(),
        Limits {
            max_bytes: 16 * 1024 * 1024,
            max_depth: 64,
        }
    );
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
