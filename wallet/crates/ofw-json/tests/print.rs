//! These tests check that a value prints as compact JSON, with every character that needs an
//! escape escaped, and that a parsed value prints as text that parses back to the same value.

#![forbid(unsafe_code)]

use ofw_json::{parse, Limits, Value};

/// This is how many times a long input repeats its character.
const LONG: usize = 4096;

fn parsed(json: &str) -> Value {
    parse(json.as_bytes(), Limits::default())
        .unwrap_or_else(|error| panic!("{json} must parse, but {error}"))
}

/// Only input in the printer's own spelling comes back byte for byte. Other escapes, such as
/// `\u000a`, print in the printer's spelling.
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
        "\"q\\\"b\\\\s\\u0001\\u001f\\b\\f\\n\\r\\t\u{7f}\u{80}\u{2028}\"",
    ] {
        assert_eq!(parsed(json).to_string(), json);
    }
}

#[test]
fn control_characters_print_with_the_shortest_escape() {
    let value = Value::String("\u{0}\u{8}\t\n\u{b}\u{c}\r\u{1f} \u{7f}\u{80}\u{9f}".into());
    assert_eq!(
        value.to_string(),
        "\"\\u0000\\b\\t\\n\\u000b\\f\\r\\u001f \u{7f}\u{80}\u{9f}\""
    );
    assert_eq!(
        parsed(r#""\u001F\u007F\u000A""#).to_string(),
        "\"\\u001f\u{7f}\\n\""
    );
}

#[test]
fn characters_json_allows_raw_print_as_themselves() {
    for raw in ["\u{7f}", "\u{80}", "\u{9f}", "\u{2028}", "\u{2029}", "/"] {
        let json = format!("\"{raw}\"");
        assert_eq!(parsed(&json).to_string(), json);
    }
}

#[test]
fn a_printed_value_is_never_longer_than_its_input() {
    let long = |unit: &str| {
        format!(
            "[\"{}\",{{\"{}\":0}}]",
            unit.repeat(LONG),
            unit.repeat(LONG)
        )
    };
    for unit in [
        "\u{7f}",
        r"\u007f",
        r"\u0001",
        r"\u000a",
        r"\n",
        "\u{2028}",
        r"\ud83d\ude00",
    ] {
        let input = long(unit);
        // The input just fits these limits, so the printed text must fit them too.
        let limits = Limits {
            max_bytes: input.len(),
            ..Limits::default()
        };
        let value = parse(input.as_bytes(), limits).expect("the input parses");
        let printed = value.to_string();
        assert!(printed.len() <= input.len(), "{unit}: {}", printed.len());
        assert_eq!(parse(printed.as_bytes(), limits), Ok(value), "{unit}");
    }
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
