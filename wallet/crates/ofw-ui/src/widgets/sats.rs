//! This module formats Bitcoin satoshi amounts and fee rates with exact integer arithmetic.

use crate::access::A11yValue;

/// This constant holds the number of satoshis in one bitcoin.
pub const SATS_PER_BTC: u64 = 100_000_000;
/// This constant caps valid Bitcoin amounts at 21,000,000 BTC in satoshis.
pub const MAX_BTC_SATS: u64 = 2_100_000_000_000_000;

const INVALID_AMOUNT: &str = "Amount invalid";

pub(super) fn amount_text(sats: Option<u64>, missing: &str) -> String {
    match sats {
        Some(v) if v > MAX_BTC_SATS => INVALID_AMOUNT.into(),
        Some(v) => format_btc_sats(v),
        None => missing.into(),
    }
}

/// `format_btc_sats` formats any `u64` satoshi count as an exact fixed-precision BTC string
/// without floats. Supply-cap checks belong to [`checked_sum_sats`] and [`sats_a11y_value`].
pub fn format_btc_sats(sats: u64) -> String {
    let whole = sats / SATS_PER_BTC;
    let frac = sats % SATS_PER_BTC;
    format!("{whole}.{frac:08} BTC")
}

/// `format_grouped_u64` inserts ASCII commas every three digits for readable integer counts.
pub fn format_grouped_u64(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `sats_a11y_value` converts an optional satoshi amount into an exact [`A11yValue::Int`].
/// Missing amounts stay unknown. A value above [`MAX_BTC_SATS`] reports the same error as paint
/// and carries no number.
pub fn sats_a11y_value(sats: Option<u64>) -> A11yValue {
    match sats {
        Some(v) if v > MAX_BTC_SATS => A11yValue::Int {
            value: None,
            text: INVALID_AMOUNT.into(),
        },
        Some(v) => {
            let text = format!("{} ({} sats)", format_btc_sats(v), format_grouped_u64(v));
            A11yValue::int(v as i64, text)
        }
        None => A11yValue::unknown_int(),
    }
}

/// `checked_sum_sats` sums `values` in `u64`, refusing overflow and sums above [`MAX_BTC_SATS`].
pub fn checked_sum_sats(values: impl IntoIterator<Item = u64>) -> Option<u64> {
    let mut total = 0_u64;
    for value in values {
        total = total.checked_add(value)?;
        if total > MAX_BTC_SATS {
            return None;
        }
    }
    Some(total)
}

/// `format_fee_rate_tenths` formats an integer BIP-141 `sat/vB` fee rate to one decimal place
/// using `vbytes = weight_wu.div_ceil(4)` and `fee_sats * 10 / vbytes`. It returns `None` when
/// `weight_wu` is zero or `fee_sats` exceeds [`MAX_BTC_SATS`].
pub fn format_fee_rate_tenths(fee_sats: u64, weight_wu: u64) -> Option<String> {
    if weight_wu == 0 || fee_sats > MAX_BTC_SATS {
        return None;
    }
    let vbytes = weight_wu.div_ceil(4);
    let tenths = u128::from(fee_sats).checked_mul(10)? / u128::from(vbytes);
    let whole = tenths / 10;
    let frac = tenths % 10;
    Some(format!("{whole}.{frac} sat/vB"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_btc_sats_handles_zero_fractional_and_supply_cap() {
        assert_eq!(format_btc_sats(0), "0.00000000 BTC");
        assert_eq!(format_btc_sats(1), "0.00000001 BTC");
        assert_eq!(format_btc_sats(125_000_500), "1.25000500 BTC");
        assert_eq!(format_btc_sats(MAX_BTC_SATS), "21000000.00000000 BTC");
    }

    #[test]
    fn sats_a11y_value_maps_known_missing_and_over_cap() {
        assert_eq!(
            sats_a11y_value(Some(50_000)),
            A11yValue::int(50_000, "0.00050000 BTC (50,000 sats)")
        );
        assert_eq!(sats_a11y_value(None), A11yValue::unknown_int());
        assert_eq!(
            sats_a11y_value(Some(MAX_BTC_SATS + 1)),
            A11yValue::Int {
                value: None,
                text: "Amount invalid".into()
            }
        );
    }

    #[test]
    fn checked_sum_and_fee_rate_cover_all_bip141_weight_remainders() {
        assert_eq!(checked_sum_sats([MAX_BTC_SATS]), Some(MAX_BTC_SATS));
        assert_eq!(checked_sum_sats([MAX_BTC_SATS, 1]), None);
        assert_eq!(checked_sum_sats([u64::MAX, 1]), None);
        assert_eq!(format_fee_rate_tenths(1_000, 0), None);
        assert_eq!(format_fee_rate_tenths(MAX_BTC_SATS + 1, 400), None);
        assert_eq!(
            format_fee_rate_tenths(2_000, 400),
            Some("20.0 sat/vB".into())
        );
        assert_eq!(
            format_fee_rate_tenths(2_000, 401),
            Some("19.8 sat/vB".into())
        );
        assert_eq!(
            format_fee_rate_tenths(2_000, 402),
            Some("19.8 sat/vB".into())
        );
        assert_eq!(
            format_fee_rate_tenths(2_000, 403),
            Some("19.8 sat/vB".into())
        );
        assert_eq!(
            format_fee_rate_tenths(1_234, 568),
            Some("8.6 sat/vB".into())
        );
    }

    #[test]
    fn over_cap_balance_paints_the_invalid_amount_message() {
        let header = crate::Header::new("Test", (2, 3)).balance_sats(Some(MAX_BTC_SATS + 1));
        assert_eq!(header.balance_text(), "Amount invalid");
    }
}
