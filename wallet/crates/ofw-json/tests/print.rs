//! These tests check that a value prints as compact JSON, with every character that needs an
//! escape escaped, and that a parsed value prints as text that parses back to the same value.

#![forbid(unsafe_code)]

use ofw_json::{parse, Limits, Value};

fn parsed(json: &str) -> Value {
    parse(json.as_bytes(), Limits::default())
        .unwrap_or_else(|error| panic!("{json} must parse, but {error}"))
}

/// Only input in the printer's own spelling comes back byte for byte. Other escapes, such as
/// `\n`, print in the printer's spelling.
#[test]
fn compact_json_prints_unchanged() {
    for json in [
        "null",
        "true",
        "false",
        "0",
        "-0",
        "2.5e3",
        "-1.5E-7",
        r#""""#,
        "[]",
        "{}",
        r#"{"a":[1,-0,2.5e3,"é😀"]}"#,
        r#"{"z":{"y":[true,false,null]},"a":[[],{}],"m":"x"}"#,
        r#""q\"b\\s\u0001\u001f\u007f""#,
    ] {
        assert_eq!(parsed(json).to_string(), json);
    }
}

#[test]
fn control_characters_print_as_unicode_escapes() {
    let value = Value::String("\u{0}\u{8}\t\n\u{b}\u{c}\r\u{1f} \u{7f}\u{80}\u{9f}".into());
    assert_eq!(
        value.to_string(),
        r#""\u0000\u0008\u0009\u000a\u000b\u000c\u000d\u001f \u007f\u0080\u009f""#
    );
    assert_eq!(parsed("\"\u{7f}\u{80}\"").to_string(), r#""\u007f\u0080""#);
    assert_eq!(parsed(r#""\u001F\u007F""#).to_string(), r#""\u001f\u007f""#);
}

#[test]
fn line_separators_print_escaped() {
    assert_eq!(parsed("\"\u{2028}\"").to_string(), "\"\\u2028\"");
    assert_eq!(
        Value::String("a\u{2029}b".into()).to_string(),
        "\"a\\u2029b\""
    );
}

#[test]
fn built_values_print_compactly() {
    let value = Value::Object(vec![
        ("id".into(), Value::Number(7u64.into())),
        ("k\"\u{1}".into(), Value::Number(u64::MAX.into())),
        ("min".into(), Value::Number(i64::MIN.into())),
        (
            "params".into(),
            Value::Array(vec![
                Value::Number((-1i64).into()),
                Value::String("a\"b\\c/".into()),
                Value::Null,
                Value::Bool(false),
            ]),
        ),
    ]);
    assert_eq!(
        value.to_string(),
        r#"{"id":7,"k\"\u0001":18446744073709551615,"min":-9223372036854775808,"params":[-1,"a\"b\\c/",null,false]}"#
    );
}

#[test]
fn printed_values_parse_back() {
    for json in [
        r#" { "a" : "x\ny\u2028\u007f\/" , "b" : [ 1.5 , { "c" : "\ud83d\ude00" } ] } "#,
        "[\" \\t\\r\\n\\b\\f\", -0.0e-0]",
    ] {
        let value = parsed(json);
        assert_eq!(parsed(&value.to_string()), value, "{json}");
    }
}
