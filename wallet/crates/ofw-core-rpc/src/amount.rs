//! This module parses Bitcoin Core BTC amounts and fee rates into exact integer satoshis.

use ofw_json::Number;

use crate::CoreRpcError;

/// This is the maximum valid bitcoin supply in satoshis, 21 million BTC.
pub const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// One bitcoin equals 10^8 satoshis.
const SATS_DECIMALS: i64 = 8;

/// Scientific notation exponents stay within this absolute bound to prevent runaway shifts.
const MAX_EXPONENT: i32 = 20;

/// Any non-zero digit at 10^16 satoshis or higher exceeds [`MAX_MONEY`].
const MAX_SATS_POWER: i64 = 15;

/// `parse_sats_u64` parses a non-negative BTC JSON number into exact satoshis without floats.
///
/// The parser accepts integers, decimals, and scientific notation with exponents in `-20..=20`.
///
/// # Errors
///
/// Negative values, values above [`MAX_MONEY`], exponents outside `-20..=20`, or non-zero digits
/// smaller than one satoshi return [`CoreRpcError::AmountOverflow`].
pub fn parse_sats_u64(num: &Number) -> Result<u64, CoreRpcError> {
    let (negative, sats) = parse_signed_sats(num.as_str())?;
    if negative {
        return Err(CoreRpcError::AmountOverflow);
    }
    Ok(sats)
}

/// `parse_sats_i64` parses a signed BTC JSON number into exact satoshis without floats.
///
/// Bitcoin Core uses signed amounts and fees in `listtransactions` and `gettransaction`.
///
/// # Errors
///
/// Magnitudes above [`MAX_MONEY`], exponents outside `-20..=20`, or non-zero digits smaller than
/// one satoshi return [`CoreRpcError::AmountOverflow`].
pub fn parse_sats_i64(num: &Number) -> Result<i64, CoreRpcError> {
    let (negative, sats) = parse_signed_sats(num.as_str())?;
    let signed = i64::try_from(sats).map_err(|_| CoreRpcError::AmountOverflow)?;
    Ok(if negative { -signed } else { signed })
}

/// `parse_feerate_sat_per_kvb` parses a Bitcoin Core BTC/kvB fee rate into positive sat/kvB.
///
/// One BTC per kilovbyte equals 10^8 satoshis per kilovbyte, so the base-10 shift matches BTC
/// amounts while refusing zero or negative rates.
///
/// # Errors
///
/// Zero, negative, oversized, or sub-satoshi fee rates return [`CoreRpcError::AmountOverflow`].
pub fn parse_feerate_sat_per_kvb(num: &Number) -> Result<u64, CoreRpcError> {
    let rate = parse_sats_u64(num)?;
    if rate == 0 {
        return Err(CoreRpcError::AmountOverflow);
    }
    Ok(rate)
}

/// This parses a JSON number string into its sign and exact magnitude in satoshis.
fn parse_signed_sats(text: &str) -> Result<(bool, u64), CoreRpcError> {
    let (negative, rest) = match text.strip_prefix('-') {
        Some(tail) => (true, tail),
        None => (false, text),
    };
    let (mantissa, exponent) = split_exponent(rest)?;
    let (int_part, frac_part) = split_decimal(mantissa)?;
    let base_scale = i64::from(exponent) + SATS_DECIMALS;
    let total = sum_integer_part(int_part, base_scale)?;
    let total = sum_fraction_part(total, frac_part, base_scale)?;
    Ok((negative, total))
}

/// This splits an optional `[eE][+-]N` suffix and validates that `|N| <= 20`.
fn split_exponent(text: &str) -> Result<(&str, i32), CoreRpcError> {
    let Some(pos) = text.find(['e', 'E']) else {
        return Ok((text, 0));
    };
    let exponent = parse_exponent(&text[pos + 1..])?;
    Ok((&text[..pos], exponent))
}

/// This parses a bounded decimal exponent without integer overflow.
fn parse_exponent(raw: &str) -> Result<i32, CoreRpcError> {
    let (negative, digits) = match raw.as_bytes().first() {
        Some(b'+') => (false, &raw[1..]),
        Some(b'-') => (true, &raw[1..]),
        _ => (false, raw),
    };
    if digits.is_empty() {
        return Err(CoreRpcError::AmountOverflow);
    }
    let mut magnitude: i32 = 0;
    for &byte in digits.as_bytes() {
        let digit = i32::from(parse_digit(byte)? as u8);
        magnitude = magnitude
            .checked_mul(10)
            .and_then(|value| value.checked_add(digit))
            .ok_or(CoreRpcError::AmountOverflow)?;
        if magnitude > MAX_EXPONENT {
            return Err(CoreRpcError::AmountOverflow);
        }
    }
    Ok(if negative { -magnitude } else { magnitude })
}

/// This splits a mantissa into its integer digits and optional fractional digits.
fn split_decimal(mantissa: &str) -> Result<(&str, &str), CoreRpcError> {
    match mantissa.split_once('.') {
        Some((int_part, frac_part)) if !int_part.is_empty() && !frac_part.is_empty() => {
            Ok((int_part, frac_part))
        }
        Some(_) => Err(CoreRpcError::AmountOverflow),
        None if !mantissa.is_empty() => Ok((mantissa, "")),
        None => Err(CoreRpcError::AmountOverflow),
    }
}

/// This sums the satoshi contribution of every digit before the decimal point.
fn sum_integer_part(int_part: &str, base_scale: i64) -> Result<u64, CoreRpcError> {
    let mut total = 0u64;
    for (idx, &byte) in int_part.as_bytes().iter().enumerate() {
        let digit = parse_digit(byte)?;
        if digit == 0 {
            continue;
        }
        let dist =
            i64::try_from(int_part.len() - 1 - idx).map_err(|_| CoreRpcError::AmountOverflow)?;
        let power = dist
            .checked_add(base_scale)
            .ok_or(CoreRpcError::AmountOverflow)?;
        total = add_scaled_digit(total, digit, power)?;
    }
    Ok(total)
}

/// This sums the satoshi contribution of every digit after the decimal point.
fn sum_fraction_part(
    mut total: u64,
    frac_part: &str,
    base_scale: i64,
) -> Result<u64, CoreRpcError> {
    for (idx, &byte) in frac_part.as_bytes().iter().enumerate() {
        let digit = parse_digit(byte)?;
        if digit == 0 {
            continue;
        }
        let pos = i64::try_from(idx)
            .ok()
            .and_then(|value| value.checked_add(1))
            .ok_or(CoreRpcError::AmountOverflow)?;
        let power = base_scale
            .checked_sub(pos)
            .ok_or(CoreRpcError::AmountOverflow)?;
        total = add_scaled_digit(total, digit, power)?;
    }
    Ok(total)
}

/// This adds `digit * 10^power` satoshis while refusing sub-satoshi digits and values over
/// [`MAX_MONEY`].
fn add_scaled_digit(total: u64, digit: u64, power: i64) -> Result<u64, CoreRpcError> {
    if !(0..=MAX_SATS_POWER).contains(&power) {
        return Err(CoreRpcError::AmountOverflow);
    }
    let term = digit * 10u64.pow(power as u32);
    let next = total
        .checked_add(term)
        .ok_or(CoreRpcError::AmountOverflow)?;
    if next > MAX_MONEY {
        return Err(CoreRpcError::AmountOverflow);
    }
    Ok(next)
}

/// This converts one ASCII digit byte into its numeric value from 0 to 9.
fn parse_digit(byte: u8) -> Result<u64, CoreRpcError> {
    if byte.is_ascii_digit() {
        Ok(u64::from(byte - b'0'))
    } else {
        Err(CoreRpcError::AmountOverflow)
    }
}
