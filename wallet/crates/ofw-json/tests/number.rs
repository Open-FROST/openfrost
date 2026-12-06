//! These tests check that a parsed number keeps its text, and converts to `u64`, `i64` or `f64`
//! only when the value fits.

#![forbid(unsafe_code)]

use ofw_json::{parse, Limits, Number, Value};

fn parsed(json: &str) -> Value {
    parse(json.as_bytes(), Limits::default())
        .unwrap_or_else(|error| panic!("{json} must parse, but {error}"))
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
