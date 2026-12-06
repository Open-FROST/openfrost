//! These tests check that `parse` accepts strict JSON, and refuses everything else with the
//! right kind and offset. `limits.rs` checks the limits on size and depth.

#![forbid(unsafe_code)]

use ofw_json::{parse, ErrorKind, JsonError, Limits, Number, Value};

/// These inputs break JSON's grammar, paired with the byte offset where parsing must stop.
const BROKEN_GRAMMAR: &[(&str, usize)] = &[
    ("", 0),
    (" ", 1),
    ("tru", 3),
    ("nul", 3),
    ("nxll", 1),
    ("falsy", 4),
    ("[truex]", 5),
    ("\"\u{0}\"", 1),
    ("\"\u{1f}\"", 1),
    (r#""\u12""#, 5),
    (r#""\u12"#, 5),
    ("\u{2028}1", 0),
    (r#"{"a":1]"#, 6),
    ("[1}", 2),
    (r#"{"a":1 "b":2}"#, 7),
    (r#"{"a":}"#, 5),
    ("[,1]", 1),
    ("[1,,2]", 3),
    // A byte order mark, and whitespace JSON doesn't allow, are refused.
    ("\u{feff}1", 0),
    ("[\u{b}1]", 1),
    ("\u{c}1", 0),
    ("\u{a0}1", 0),
    ("-", 1),
    ("1.", 2),
    ("1e", 2),
    ("1e+", 3),
    (".5", 0),
    ("+1", 0),
    ("[1 2]", 3),
    (r#"{"a" 1}"#, 5),
    ("{1:2}", 1),
    (r#""abc"#, 4),
    ("\"a\nb\"", 2),
    (r#""\x""#, 2),
    (r#""\u12g4""#, 5),
];

/// This table pairs each error kind and a byte offset with the message `Display` must write.
const ERROR_MESSAGES: &[(ErrorKind, usize, &str)] = &[
    (
        ErrorKind::TooDeep,
        64,
        "the JSON nests deeper than the limit, at byte 64",
    ),
    (
        ErrorKind::TooLarge,
        16,
        "the JSON is over the size or value limit, at byte 16",
    ),
    (
        ErrorKind::DuplicateKey,
        7,
        "an object repeats a key, at byte 7",
    ),
    (
        ErrorKind::InvalidUtf8,
        1,
        "the JSON isn't valid UTF-8, at byte 1",
    ),
    (
        ErrorKind::LoneSurrogate,
        1,
        "a string holds a lone surrogate, at byte 1",
    ),
    (
        ErrorKind::Syntax,
        3,
        "the JSON has a syntax error, at byte 3",
    ),
    (
        ErrorKind::TrailingData,
        2,
        "more data follows the value, at byte 2",
    ),
];

fn parsed(json: &str) -> Value {
    parse(json.as_bytes(), Limits::default())
        .unwrap_or_else(|error| panic!("{json} must parse, but {error}"))
}

fn refused(input: &[u8]) -> JsonError {
    match parse(input, Limits::default()) {
        Ok(value) => panic!("{input:?} must be refused, but parsed as {value:?}"),
        Err(error) => error,
    }
}

fn error(kind: ErrorKind, offset: usize) -> JsonError {
    JsonError { offset, kind }
}

#[test]
fn nested_values_parse() {
    let value = parsed(r#"{"a":[1,-0,2.5e3,"é😀"]}"#);
    let Value::Object(members) = &value else {
        panic!("{value:?} must be an object");
    };
    assert_eq!(members.len(), 1);
    let Some(Value::Array(items)) = value.get("a") else {
        panic!("{value:?} must hold an array at a");
    };
    let [Value::Number(one), Value::Number(zero), Value::Number(big), text] = items.as_slice()
    else {
        panic!("{items:?} must hold three numbers and a string");
    };
    assert_eq!(one.as_u64(), Some(1));
    assert_eq!((zero.as_str(), zero.as_i64()), ("-0", Some(0)));
    assert_eq!((big.as_str(), big.as_f64()), ("2.5e3", Some(2500.0)));
    assert_eq!(text, &Value::String("é😀".into()));
}

#[test]
fn every_kind_of_value_parses() {
    assert_eq!(
        parsed(" \t\n\r[ true , false,null ,\"\", { } ,[]] \n"),
        Value::Array(vec![
            Value::Bool(true),
            Value::Bool(false),
            Value::Null,
            Value::String(String::new()),
            Value::Object(Vec::new()),
            Value::Array(Vec::new()),
        ])
    );
}

#[test]
fn objects_keep_their_order() {
    let value = parsed(r#"{"z":1,"a":2,"m":3}"#);
    let Value::Object(members) = &value else {
        panic!("{value:?} must be an object");
    };
    let keys: Vec<&str> = members.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["z", "a", "m"]);
    assert_eq!(value.get("a"), Some(&Value::Number(2u64.into())));
    assert_eq!(value.get("b"), None);
    assert_eq!(parsed("[1]").get("a"), None);
    assert_ne!(value, parsed(r#"{"a":2,"z":1,"m":3}"#));
    let built = Value::Object(vec![
        ("k".into(), Value::Bool(true)),
        ("k".into(), Value::Bool(false)),
    ]);
    assert_eq!(built.get("k"), Some(&Value::Bool(true)));
}

#[test]
fn escapes_decode() {
    assert_eq!(
        parsed(r#""\"\\\/\b\f\n\r\t\u0041\u00e9\ud83d\ude00""#),
        Value::String("\"\\/\u{8}\u{c}\n\r\tAé😀".into())
    );
    assert_eq!(
        parsed(r#""\u00E9\uD83D\uDE00""#),
        Value::String("é😀".into())
    );
    for (input, expected) in [
        (r#""\ud7ff""#, "\u{d7ff}"),
        (r#""\ue000""#, "\u{e000}"),
        (r#""\ud800\udc00""#, "\u{10000}"),
        (r#""\udbff\udfff""#, "\u{10ffff}"),
    ] {
        assert_eq!(parsed(input), Value::String(expected.into()), "{input}");
    }
}

#[test]
fn raw_characters_and_empty_keys_parse() {
    assert_eq!(
        parsed("{\"\":\"\u{7f}\u{80} é\u{2028}\"}"),
        Value::Object(vec![(
            String::new(),
            Value::String("\u{7f}\u{80} é\u{2028}".into())
        )])
    );
}

#[test]
fn a_leading_zero_is_refused() {
    assert_eq!(refused(b"[01]"), error(ErrorKind::Syntax, 2));
    assert_eq!(refused(b"-01"), error(ErrorKind::Syntax, 2));
    assert_eq!(refused(b"01"), error(ErrorKind::Syntax, 1));
}

#[test]
fn a_trailing_comma_is_refused() {
    assert_eq!(refused(b"[1,]"), error(ErrorKind::Syntax, 3));
    assert_eq!(refused(br#"{"a":1,}"#), error(ErrorKind::Syntax, 7));
}

#[test]
fn a_repeated_key_is_refused() {
    assert_eq!(
        refused(br#"{"a":1,"a":2}"#),
        error(ErrorKind::DuplicateKey, 7)
    );
    // Keys are compared after their escapes are decoded.
    assert_eq!(
        refused(br#"{"a":1,"\u0061":2}"#),
        error(ErrorKind::DuplicateKey, 7)
    );
    // The same key may appear in different objects.
    parsed(r#"{"a":{"a":1},"b":[{"a":1},{"a":2}]}"#);
}

#[test]
fn a_lone_surrogate_is_refused() {
    for input in [
        r#""\ud800""#,
        r#""\udbff""#,
        r#""\udc00""#,
        r#""\udfff""#,
        r#""\ud800\u0041""#,
        r#""\ud800\ud800""#,
        r#""\ud800\udbff""#,
        r#""\ud800\ue000""#,
        r#""\ud800x""#,
    ] {
        assert_eq!(
            refused(input.as_bytes()),
            error(ErrorKind::LoneSurrogate, 1),
            "{input}"
        );
    }
}

#[test]
fn invalid_utf8_is_refused() {
    assert_eq!(
        refused(&[0x22, 0xff, 0x22]),
        error(ErrorKind::InvalidUtf8, 1)
    );
    // An encoded surrogate is invalid UTF-8 too.
    assert_eq!(
        refused(&[0x22, 0x61, 0xed, 0xa0, 0x80, 0x22]),
        error(ErrorKind::InvalidUtf8, 2)
    );
    // The whole input is checked as UTF-8 first, so invalid bytes win over an earlier syntax
    // error.
    assert_eq!(refused(b"[}\xff"), error(ErrorKind::InvalidUtf8, 2));
}

#[test]
fn data_after_the_value_is_refused() {
    assert_eq!(refused(b"1 2"), error(ErrorKind::TrailingData, 2));
    assert_eq!(refused(b"{} x"), error(ErrorKind::TrailingData, 3));
    // A word with letters after the word is a whole value followed by more data.
    assert_eq!(refused(b"truex"), error(ErrorKind::TrailingData, 4));
}

#[test]
fn broken_grammar_is_refused() {
    for &(input, offset) in BROKEN_GRAMMAR {
        assert_eq!(
            refused(input.as_bytes()),
            error(ErrorKind::Syntax, offset),
            "{input:?}"
        );
    }
}

#[test]
fn numbers_convert_only_when_they_fit() {
    let number = |json: &str| match parsed(json) {
        Value::Number(number) => number,
        other => panic!("{json} must be a number, not {other:?}"),
    };
    assert_eq!(number("18446744073709551615").as_u64(), Some(u64::MAX));
    assert_eq!(number("18446744073709551616").as_u64(), None);
    assert_eq!(number("-1").as_u64(), None);
    assert_eq!(number("-1").as_i64(), Some(-1));
    assert_eq!(number("-9223372036854775808").as_i64(), Some(i64::MIN));
    assert_eq!(number("9223372036854775808").as_i64(), None);
    assert_eq!(number("1.0").as_u64(), None);
    assert_eq!(number("1e3").as_i64(), None);
    assert_eq!(number("1E3").as_f64(), Some(1000.0));
    assert_eq!(number("1e+2").as_f64(), Some(100.0));
    let zero = number("-0");
    assert_eq!((zero.as_u64(), zero.as_i64()), (None, Some(0)));
    assert!(zero
        .as_f64()
        .is_some_and(|zero| zero == 0.0 && zero.is_sign_negative()));
    assert_eq!(number("1e400").as_f64(), None);
    assert_eq!(number("-1e400").as_f64(), None);
    assert_eq!(number("0.00012345").as_str(), "0.00012345");
    assert_eq!(Number::from(7u64).as_str(), "7");
    assert_eq!(Number::from(-7i64).as_i64(), Some(-7));
    assert_ne!(number("1.0"), number("1"));
}

#[test]
fn errors_name_the_problem_and_its_offset() {
    for &(kind, offset, expected) in ERROR_MESSAGES {
        assert_eq!(error(kind, offset).to_string(), expected);
    }
}
