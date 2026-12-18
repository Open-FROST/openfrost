//! This fuzz target feeds arbitrary text and integers to the amount and fee helpers of
//! `ofw_wallet`. It checks that parsing never panics and that every accepted amount stays within
//! `MAX_MONEY` and round-trips through its formatter. It also checks that a fee by weight equals
//! the fee for the BIP-141 virtual size.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_wallet::{
    format_btc, format_sats, parse_amount, parse_btc_to_sats, parse_sats, AmountUnit, FeeRate,
    MAX_MONEY,
};

/// BIP-141 weight units in one virtual byte.
const WEIGHT_UNITS_PER_VBYTE: u64 = 4;

fn le_u64(data: &[u8], at: usize) -> Option<u64> {
    let bytes = data.get(at..at + 8)?;
    Some(u64::from_le_bytes(bytes.try_into().expect("8-byte field")))
}

/// Checks that every amount up to `MAX_MONEY` formats to text that parses back exactly.
fn check_formatted_amount(sats: u64) {
    assert_eq!(parse_btc_to_sats(&format_btc(sats)), Ok(sats));
    for unit in [AmountUnit::Btc, AmountUnit::Sats] {
        assert_eq!(parse_amount(&format_sats(sats, unit), unit), Ok(sats));
    }
}

/// Checks that a fee by weight equals the fee for the rounded-up virtual size.
fn check_fee(rate: u64, weight: u64) {
    let Ok(fee_rate) = FeeRate::from_sat_per_kvb(rate) else {
        return;
    };
    let vbytes = weight.div_ceil(WEIGHT_UNITS_PER_VBYTE);
    assert_eq!(
        fee_rate.fee_for_weight(weight),
        fee_rate.fee_for_vbytes(vbytes)
    );
}

fuzz_target!(|data: &[u8]| {
    if let (Some(a), Some(b)) = (le_u64(data, 0), le_u64(data, 8)) {
        check_formatted_amount(a % (MAX_MONEY + 1));
        check_fee(a, b);
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(sats) = parse_btc_to_sats(text) {
        assert!(sats <= MAX_MONEY);
        assert_eq!(parse_btc_to_sats(&format_btc(sats)), Ok(sats));
    }
    if let Ok(sats) = parse_sats(text) {
        assert_eq!(sats.to_string(), text);
    }
});
