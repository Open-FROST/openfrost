//! Integration tests for float-free base-10 bitcoin amount and fee-rate parsing.

#![forbid(unsafe_code)]

use ofw_core_rpc::{
    parse_feerate_sat_per_kvb, parse_sats_i64, parse_sats_u64, CoreRpcError, MAX_MONEY,
};
use ofw_json::{parse, Limits, Number, Value};

fn json_number(text: &str) -> Number {
    match parse(text.as_bytes(), Limits::default()).expect("fixture is valid JSON number") {
        Value::Number(num) => num,
        other => panic!("expected JSON number, got {other:?}"),
    }
}

#[test]
fn parse_sats_u64_accepts_exact_decimal_and_scientific_values() {
    let cases = [
        ("0", 0u64),
        ("0.00000000", 0),
        ("0.00000000000", 0),
        ("0.00000001", 1),
        ("0.0000000100", 1),
        ("0.29", 29_000_000),
        ("1.23456789", 123_456_789),
        ("21000000", MAX_MONEY),
        ("21000000.00000000", MAX_MONEY),
        ("1e-05", 1_000),
        ("2.5E-05", 2_500),
        ("1e-8", 1),
        ("2100000000000000e-8", MAX_MONEY),
        ("0.000000000000000000001e20", 10_000_000),
        ("0e-20", 0),
        ("0e+20", 0),
    ];
    for (text, expected) in cases {
        let num = json_number(text);
        assert_eq!(
            parse_sats_u64(&num).expect("amount parses"),
            expected,
            "failed on {text}"
        );
    }
}

#[test]
fn parse_sats_u64_refuses_negative_sub_satoshi_overflow_and_large_exponents() {
    let invalid = [
        "-0",
        "-0.00000001",
        "0.000000001",
        "1.5e-8",
        "1e-9",
        "21000000.00000001",
        "21000001",
        "1e99",
        "1e-99",
        "0e21",
        "0e-21",
        "1e20",
        "0.000000000001e20",
    ];
    for text in invalid {
        let num = json_number(text);
        assert!(
            matches!(parse_sats_u64(&num), Err(CoreRpcError::AmountOverflow)),
            "expected AmountOverflow for {text}"
        );
    }
}

#[test]
fn parse_sats_i64_handles_signed_wallet_amounts_and_fees() {
    let cases = [
        ("0", 0i64),
        ("-0", 0),
        ("-0.00012345", -12_345),
        ("0.00012345", 12_345),
        ("-21000000.00000000", -(MAX_MONEY as i64)),
        ("21000000.00000000", MAX_MONEY as i64),
        ("-1e-05", -1_000),
    ];
    for (text, expected) in cases {
        let num = json_number(text);
        assert_eq!(
            parse_sats_i64(&num).expect("signed amount parses"),
            expected,
            "failed on {text}"
        );
    }

    for bad in ["-21000000.00000001", "-0.000000001", "-1e99"] {
        let num = json_number(bad);
        assert!(
            matches!(parse_sats_i64(&num), Err(CoreRpcError::AmountOverflow)),
            "expected AmountOverflow for {bad}"
        );
    }
}

#[test]
fn parse_feerate_sat_per_kvb_requires_positive_in_range_rates() {
    assert_eq!(
        parse_feerate_sat_per_kvb(&json_number("0.00001000")).expect("1 sat/vB"),
        1_000
    );
    assert_eq!(
        parse_feerate_sat_per_kvb(&json_number("1e-05")).expect("1 sat/vB sci"),
        1_000
    );
    assert_eq!(
        parse_feerate_sat_per_kvb(&json_number("0.00025310")).expect("25.31 sat/vB"),
        25_310
    );

    for bad in ["0", "0.00000000", "-1", "-0.00001", "0.000000001", "1e99"] {
        let num = json_number(bad);
        assert!(
            matches!(
                parse_feerate_sat_per_kvb(&num),
                Err(CoreRpcError::AmountOverflow)
            ),
            "expected AmountOverflow for {bad}"
        );
    }
}
