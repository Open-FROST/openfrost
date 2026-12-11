//! This module parses Electrum BTC-per-kilobyte fee numbers into satoshis without floating point.

use ofw_json::Number;

use crate::{ElectrumError, MAX_MONEY};

/// One bitcoin equals 100,000,000 satoshis, which is 10^8.
const SATS_PER_BTC: u64 = 100_000_000;

/// Exponents beyond +/-20 are rejected before base-10 digit shifting.
const MAX_ABS_EXPONENT: i32 = 20;

/// A fee JSON number text keeps at most 128 ASCII bytes.
const MAX_NUMBER_TEXT_LEN: usize = 128;

/// `parse_electrum_feerate_sat_per_kvb` converts an Electrum `estimatefee` number to sat/kvB.
///
/// Electrum returns BTC per 1000 virtual bytes and uses `-1` when no estimate exists. Scientific
/// notation such as `1e-05` parses with exact base-10 integer arithmetic.
///
/// # Errors
///
/// Non-positive values other than `-1`, exponents past `+/-20`, sub-satoshi digits and amounts
/// above [`MAX_MONEY`] give [`ElectrumError::AmountOverflow`].
pub fn parse_electrum_feerate_sat_per_kvb(num: &Number) -> Result<Option<u64>, ElectrumError> {
    let (negative, sats) = parse_btc_to_sats(num.as_str())?;
    if negative {
        if sats == SATS_PER_BTC {
            return Ok(None);
        }
        return Err(ElectrumError::AmountOverflow);
    }
    if sats == 0 {
        return Err(ElectrumError::AmountOverflow);
    }
    Ok(Some(sats))
}

/// Converts a JSON decimal or scientific-notation BTC string into `(is_negative, abs_sats)`.
fn parse_btc_to_sats(text: &str) -> Result<(bool, u64), ElectrumError> {
    if text.is_empty() || text.len() > MAX_NUMBER_TEXT_LEN {
        return Err(ElectrumError::AmountOverflow);
    }
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exp) = split_exponent(unsigned)?;
    let (int_part, frac_part) = split_decimal(mantissa)?;
    let sats = accumulate_sats(int_part, frac_part, exp)?;
    Ok((negative, sats))
}

/// Splits an optional `[eE][+-]?digits` suffix and enforces `|exp| <= 20`.
fn split_exponent(text: &str) -> Result<(&str, i32), ElectrumError> {
    let Some(pos) = text.find(['e', 'E']) else {
        return Ok((text, 0));
    };
    let (mantissa, exp_raw) = (&text[..pos], &text[pos + 1..]);
    let exp = parse_exponent(exp_raw)?;
    Ok((mantissa, exp))
}

/// Parses a signed ASCII decimal exponent and bounds its magnitude to `MAX_ABS_EXPONENT`.
fn parse_exponent(raw: &str) -> Result<i32, ElectrumError> {
    let (neg, digits) = match raw.as_bytes().first() {
        Some(b'-') => (true, &raw[1..]),
        Some(b'+') => (false, &raw[1..]),
        _ => (false, raw),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ElectrumError::AmountOverflow);
    }
    let mut mag: i32 = 0;
    for byte in digits.bytes() {
        mag = mag
            .checked_mul(10)
            .and_then(|v| v.checked_add(i32::from(byte - b'0')))
            .ok_or(ElectrumError::AmountOverflow)?;
        if mag > MAX_ABS_EXPONENT {
            return Err(ElectrumError::AmountOverflow);
        }
    }
    Ok(if neg { -mag } else { mag })
}

/// Splits `mantissa` into validated integer and optional fraction digit slices.
fn split_decimal(mantissa: &str) -> Result<(&str, &str), ElectrumError> {
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((int_s, frac_s)) => {
            if frac_s.is_empty() || frac_s.contains('.') {
                return Err(ElectrumError::AmountOverflow);
            }
            (int_s, frac_s)
        }
        None => (mantissa, ""),
    };
    let int_ok = !int_part.is_empty() && int_part.bytes().all(|b| b.is_ascii_digit());
    let frac_ok = frac_part.bytes().all(|b| b.is_ascii_digit());
    if !int_ok || !frac_ok {
        return Err(ElectrumError::AmountOverflow);
    }
    Ok((int_part, frac_part))
}

/// Shifts integer and fractional digits by `exp + 8` and sums satoshis up to `MAX_MONEY`.
fn accumulate_sats(int_part: &str, frac_part: &str, exp: i32) -> Result<u64, ElectrumError> {
    let mut total: u64 = 0;
    let int_len = i64::try_from(int_part.len()).map_err(|_| ElectrumError::AmountOverflow)?;
    for (idx, byte) in int_part.bytes().enumerate() {
        let place = int_len - 1 - idx as i64;
        add_digit(&mut total, byte - b'0', place + i64::from(exp) + 8)?;
    }
    for (idx, byte) in frac_part.bytes().enumerate() {
        let place = -(idx as i64 + 1);
        add_digit(&mut total, byte - b'0', place + i64::from(exp) + 8)?;
    }
    Ok(total)
}

/// Adds `digit * 10^pow10` to `total`, refusing sub-satoshi digits and `MAX_MONEY` overflow.
fn add_digit(total: &mut u64, digit: u8, pow10: i64) -> Result<(), ElectrumError> {
    if digit == 0 {
        return Ok(());
    }
    if !(0..=15).contains(&pow10) {
        return Err(ElectrumError::AmountOverflow);
    }
    let scale = 10u64.pow(pow10 as u32);
    let term = u64::from(digit)
        .checked_mul(scale)
        .ok_or(ElectrumError::AmountOverflow)?;
    let next = total
        .checked_add(term)
        .ok_or(ElectrumError::AmountOverflow)?;
    if next > MAX_MONEY {
        return Err(ElectrumError::AmountOverflow);
    }
    *total = next;
    Ok(())
}
