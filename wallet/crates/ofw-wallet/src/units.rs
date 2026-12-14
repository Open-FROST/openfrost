//! This module formats and parses exact Bitcoin amounts and fee rates without floats.

use crate::WalletError;

/// Bitcoin caps total supply at 21,000,000 BTC, which equals 2,100,000,000,000,000 satoshis.
pub const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// One bitcoin equals 100,000,000 satoshis.
pub const SATS_PER_BTC: u64 = 100_000_000;

/// Coinbase outputs require 100 confirmations before the wallet treats them as spendable.
pub const COINBASE_MATURITY: u64 = 100;

/// Maximum fee rate accepted from untrusted Electrum fee estimates (10,000 sat/vB).
pub const MAX_SANE_FEERATE_SAT_PER_KVB: u64 = 10_000_000;

/// Maximum fractional decimal digits allowed in a BTC string.
const BTC_DECIMALS: usize = 8;

/// Virtual bytes in one kilovbyte.
const VBYTES_PER_KVB: u128 = 1_000;

/// BIP-141 weight units in one virtual byte.
const WEIGHT_UNITS_PER_VBYTE: u64 = 4;

/// This chooses how the wallet formats and parses user-facing amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmountUnit {
    /// Format and parse amounts in whole bitcoins with up to eight decimal places.
    Btc,
    /// Format and parse amounts as integer satoshis.
    Sats,
}

/// `parse_btc_to_sats` parses a strict unsigned BTC decimal string into exact satoshis.
///
/// The parser refuses whitespace, signs, exponents, leading zeros on multi-digit integers, and
/// more than eight fractional digits.
///
/// # Errors
///
/// Grammar violations return [`WalletError::InvalidAmount`]. Values above [`MAX_MONEY`] return
/// [`WalletError::AmountOutOfRange`].
pub fn parse_btc_to_sats(text: &str) -> Result<u64, WalletError> {
    let (whole_str, frac_str) = split_decimal(text)?;
    validate_whole_digits(whole_str)?;
    let frac_sats = parse_fraction(frac_str)?;
    let whole_btc = parse_u64_checked(whole_str)?;
    let whole_sats = whole_btc
        .checked_mul(SATS_PER_BTC)
        .ok_or(WalletError::AmountOutOfRange)?;
    let total = whole_sats
        .checked_add(frac_sats)
        .ok_or(WalletError::AmountOutOfRange)?;
    if total > MAX_MONEY {
        return Err(WalletError::AmountOutOfRange);
    }
    Ok(total)
}

/// `parse_sats` parses a strict unsigned integer satoshi string bounded by [`MAX_MONEY`].
///
/// # Errors
///
/// Grammar violations return [`WalletError::InvalidAmount`]. Values above [`MAX_MONEY`] return
/// [`WalletError::AmountOutOfRange`].
pub fn parse_sats(text: &str) -> Result<u64, WalletError> {
    validate_whole_digits(text)?;
    let value = parse_u64_checked(text)?;
    if value > MAX_MONEY {
        return Err(WalletError::AmountOutOfRange);
    }
    Ok(value)
}

/// `parse_amount` parses `text` according to `unit`.
///
/// # Errors
///
/// Grammar violations return [`WalletError::InvalidAmount`]. Values above [`MAX_MONEY`] return
/// [`WalletError::AmountOutOfRange`].
pub fn parse_amount(text: &str, unit: AmountUnit) -> Result<u64, WalletError> {
    match unit {
        AmountUnit::Btc => parse_btc_to_sats(text),
        AmountUnit::Sats => parse_sats(text),
    }
}

/// `format_btc` formats `sats` as an exact trimmed decimal BTC string without floats.
pub fn format_btc(sats: u64) -> String {
    let whole = sats / SATS_PER_BTC;
    let frac = sats % SATS_PER_BTC;
    if frac == 0 {
        return whole.to_string();
    }
    let padded = format!("{frac:08}");
    let trimmed = padded.trim_end_matches('0');
    format!("{whole}.{trimmed}")
}

/// `format_sats` formats `sats` according to `unit`.
pub fn format_sats(sats: u64, unit: AmountUnit) -> String {
    match unit {
        AmountUnit::Btc => format_btc(sats),
        AmountUnit::Sats => sats.to_string(),
    }
}

/// This holds a positive fee rate in satoshis per 1,000 virtual bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FeeRate {
    sat_per_kvb: u64,
}

impl FeeRate {
    /// `from_sat_per_kvb` validates and wraps a positive sat/kvB fee rate.
    ///
    /// # Errors
    ///
    /// Zero rates or rates above [`MAX_MONEY`] return [`WalletError::InvalidFeeRate`].
    pub fn from_sat_per_kvb(sat_per_kvb: u64) -> Result<Self, WalletError> {
        if sat_per_kvb == 0 || sat_per_kvb > MAX_MONEY {
            return Err(WalletError::InvalidFeeRate);
        }
        Ok(Self { sat_per_kvb })
    }

    /// `from_sat_per_vb` converts a whole sat/vB rate into a [`FeeRate`].
    ///
    /// # Errors
    ///
    /// Zero rates or rates above [`MAX_MONEY`] sat/kvB return [`WalletError::InvalidFeeRate`].
    pub fn from_sat_per_vb(sat_per_vb: u64) -> Result<Self, WalletError> {
        let kvb = sat_per_vb
            .checked_mul(1_000)
            .ok_or(WalletError::InvalidFeeRate)?;
        Self::from_sat_per_kvb(kvb)
    }

    /// `sat_per_kvb` returns the underlying rate in satoshis per 1,000 virtual bytes.
    pub const fn sat_per_kvb(self) -> u64 {
        self.sat_per_kvb
    }

    /// `fee_for_vbytes` computes the exact ceiling fee in satoshis for `vbytes`.
    ///
    /// # Errors
    ///
    /// Fees above [`MAX_MONEY`] return [`WalletError::AmountOutOfRange`].
    pub fn fee_for_vbytes(self, vbytes: u64) -> Result<u64, WalletError> {
        ceil_div_fee(self.sat_per_kvb, vbytes, VBYTES_PER_KVB)
    }

    /// `fee_for_weight` computes the ceiling fee in satoshis for a transaction of `weight_units`.
    ///
    /// The fee uses the BIP-141 virtual size `ceil(weight_units / 4)`, as Bitcoin Core does, so
    /// it always equals [`Self::fee_for_vbytes`] for that virtual size.
    ///
    /// # Errors
    ///
    /// Fees above [`MAX_MONEY`] return [`WalletError::AmountOutOfRange`].
    pub fn fee_for_weight(self, weight_units: u64) -> Result<u64, WalletError> {
        self.fee_for_vbytes(weight_units.div_ceil(WEIGHT_UNITS_PER_VBYTE))
    }
}

/// Computes `ceil(rate * size / denom)` in `u128` and bounds the result by [`MAX_MONEY`].
fn ceil_div_fee(rate: u64, size: u64, denom: u128) -> Result<u64, WalletError> {
    let product = u128::from(rate)
        .checked_mul(u128::from(size))
        .ok_or(WalletError::AmountOutOfRange)?;
    let rounded = product
        .checked_add(denom - 1)
        .ok_or(WalletError::AmountOutOfRange)?
        / denom;
    let fee = u64::try_from(rounded).map_err(|_| WalletError::AmountOutOfRange)?;
    if fee > MAX_MONEY {
        return Err(WalletError::AmountOutOfRange);
    }
    Ok(fee)
}

/// Splits a strict decimal text into whole and optional fractional parts.
fn split_decimal(text: &str) -> Result<(&str, &str), WalletError> {
    match text.split_once('.') {
        Some((whole, frac)) if !whole.is_empty() && !frac.is_empty() => Ok((whole, frac)),
        Some(_) => Err(WalletError::InvalidAmount),
        None if !text.is_empty() => Ok((text, "")),
        None => Err(WalletError::InvalidAmount),
    }
}

/// Checks that `digits` holds ASCII digits without leading zeros on multi-digit values.
fn validate_whole_digits(digits: &str) -> Result<(), WalletError> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WalletError::InvalidAmount);
    }
    if digits.len() > 1 && digits.as_bytes()[0] == b'0' {
        return Err(WalletError::InvalidAmount);
    }
    Ok(())
}

/// Parses an already-validated ASCII digit string into `u64`, mapping overflow to out-of-range.
fn parse_u64_checked(digits: &str) -> Result<u64, WalletError> {
    let mut acc = 0u64;
    for byte in digits.bytes() {
        let digit = u64::from(byte - b'0');
        acc = acc
            .checked_mul(10)
            .and_then(|value| value.checked_add(digit))
            .ok_or(WalletError::AmountOutOfRange)?;
    }
    Ok(acc)
}

/// Parses up to eight fractional BTC digits into satoshis.
fn parse_fraction(frac: &str) -> Result<u64, WalletError> {
    if frac.len() > BTC_DECIMALS || !frac.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WalletError::InvalidAmount);
    }
    let mut sats = 0u64;
    for byte in frac.bytes() {
        sats = sats * 10 + u64::from(byte - b'0');
    }
    let shift = (BTC_DECIMALS - frac.len()) as u32;
    Ok(sats * 10u64.pow(shift))
}
