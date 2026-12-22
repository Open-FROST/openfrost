//! The selector applies BIP 141 weight accounting to BIP 341 key-path spends.

use crate::{add_money, money, Error, Recipient, Script};

pub(crate) const WU_PER_BYTE: u64 = 4;
pub(crate) const VBYTES_PER_KVB: u128 = 1_000;
const VERSION_AND_LOCKTIME_BYTES: u64 = 8;
const MARKER_AND_FLAG_WEIGHT: u64 = 2;
const SMALL_COUNT_BYTES: u64 = 1;
pub(crate) const FIRST_WIDE_COUNT: u16 = 0xfd;
const COUNT_FIELDS: u64 = 2;
const STRIPPED_INPUT_BYTES: u64 = 41;
const DEFAULT_SIGNATURE_BYTES: u64 = 64;
const WITNESS_COUNT_AND_LENGTH: u64 = 2;
const INPUT_WITNESS_WEIGHT: u64 = WITNESS_COUNT_AND_LENGTH + DEFAULT_SIGNATURE_BYTES;
const AMOUNT_BYTES: u64 = 8;
pub(crate) const P2TR_SCRIPT_BYTES: u64 = 34;

/// Overhead covers the version, locktime, two one-byte counts, SegWit marker and flag.
pub const TX_OVERHEAD_WEIGHT: u64 = (VERSION_AND_LOCKTIME_BYTES + COUNT_FIELDS * SMALL_COUNT_BYTES)
    * WU_PER_BYTE
    + MARKER_AND_FLAG_WEIGHT;
/// Each input has an outpoint, empty scriptSig, sequence and one default-sighash signature.
pub const KEY_PATH_INPUT_WEIGHT: u64 = STRIPPED_INPUT_BYTES * WU_PER_BYTE + INPUT_WITNESS_WEIGHT;
/// Each Taproot output has an amount, one-byte length and 34-byte scriptPubKey.
pub const P2TR_OUTPUT_WEIGHT: u64 =
    (AMOUNT_BYTES + SMALL_COUNT_BYTES + P2TR_SCRIPT_BYTES) * WU_PER_BYTE;

/// The selector caps rates at the wallet's limit for untrusted fee estimates.
pub const MAX_SANE_FEERATE_SAT_PER_KVB: u64 = 10_000_000;

/// `FeeRate` stores a positive integer in satoshis per 1,000 virtual bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeRate(u64);

impl FeeRate {
    /// This constructor rejects zero and rates above [`MAX_SANE_FEERATE_SAT_PER_KVB`].
    pub fn from_sat_per_kvb(rate: u64) -> Result<Self, Error> {
        if !(1..=MAX_SANE_FEERATE_SAT_PER_KVB).contains(&rate) {
            return Err(Error::InvalidFeeRate);
        }
        Ok(Self(rate))
    }

    /// This method returns the rate in satoshis per 1,000 virtual bytes.
    pub const fn sat_per_kvb(self) -> u64 {
        self.0
    }

    /// The calculation rounds weight up to whole virtual bytes and then rounds the fee up to whole satoshis.
    pub fn fee_for_weight(self, weight: u64) -> Result<u64, Error> {
        let vbytes = weight.div_ceil(WU_PER_BYTE);
        let product = u128::from(vbytes)
            .checked_mul(self.0.into())
            .ok_or(Error::Overflow)?;
        let fee = product.div_ceil(VBYTES_PER_KVB);
        money(u64::try_from(fee).map_err(|_| Error::Overflow)?)
    }
}

// CompactSize prefixes the value with a tag for the three wider encodings.
fn compact_size(value: u64) -> u64 {
    const TAG_AND_U16: u64 = 3;
    const TAG_AND_U32: u64 = 5;
    const TAG_AND_U64: u64 = 9;
    match value {
        n if n < u64::from(FIRST_WIDE_COUNT) => SMALL_COUNT_BYTES,
        n if u16::try_from(n).is_ok() => TAG_AND_U16,
        n if u32::try_from(n).is_ok() => TAG_AND_U32,
        _ => TAG_AND_U64,
    }
}

/// The output weight includes the amount, CompactSize length and script bytes.
pub fn output_weight(script: Script) -> Result<u64, Error> {
    let len = script.byte_len();
    len.checked_add(compact_size(len))
        .and_then(|size| size.checked_add(AMOUNT_BYTES))
        .and_then(|size| size.checked_mul(WU_PER_BYTE))
        .ok_or(Error::Overflow)
}

pub(crate) fn extra_count_weight(count: u64) -> Result<u64, Error> {
    compact_size(count)
        .checked_sub(SMALL_COUNT_BYTES)
        .and_then(|bytes| bytes.checked_mul(WU_PER_BYTE))
        .ok_or(Error::Overflow)
}

pub(crate) fn check_minimum(inputs: usize, weight: u64) -> Result<(), Error> {
    let witness = u64::try_from(inputs)
        .ok()
        .and_then(|n| n.checked_mul(INPUT_WITNESS_WEIGHT))
        .and_then(|sum| sum.checked_add(MARKER_AND_FLAG_WEIGHT))
        .ok_or(Error::Overflow)?;
    let stripped = weight.checked_sub(witness).ok_or(Error::Overflow)? / WU_PER_BYTE;
    if stripped < crate::MIN_STANDARD_TX_STRIPPED_BYTES {
        return Err(Error::TooSmall);
    }
    Ok(())
}

/// This function measures inputs, recipients and optional P2TR change.
/// The calculation includes extra CompactSize bytes for large input and output counts.
pub fn transaction_weight(
    inputs: u64,
    recipients: &[Recipient],
    change: bool,
) -> Result<u64, Error> {
    Payments::new(recipients)?.weight(inputs, change)
}

// Sum output weights once. Subset search only changes the input count and change bit.
pub(crate) struct Payments {
    pub(crate) amount: u64,
    count: u64,
    outputs: u64,
}

impl Payments {
    pub(crate) fn new(recipients: &[Recipient]) -> Result<Self, Error> {
        let count = u64::try_from(recipients.len()).map_err(|_| Error::Overflow)?;
        let mut amount = 0;
        let mut outputs = 0_u64;
        for recipient in recipients {
            amount = add_money(amount, money(recipient.value)?)?;
            outputs = outputs
                .checked_add(output_weight(recipient.script)?)
                .ok_or(Error::Overflow)?;
        }
        Ok(Self {
            amount,
            count,
            outputs,
        })
    }

    pub(crate) fn weight(&self, inputs: u64, change: bool) -> Result<u64, Error> {
        let count = self
            .count
            .checked_add(u64::from(change))
            .ok_or(Error::Overflow)?;
        let parts = [
            TX_OVERHEAD_WEIGHT,
            extra_count_weight(inputs)?,
            extra_count_weight(count)?,
            inputs
                .checked_mul(KEY_PATH_INPUT_WEIGHT)
                .ok_or(Error::Overflow)?,
            self.outputs,
            if change { P2TR_OUTPUT_WEIGHT } else { 0 },
        ];
        parts.into_iter().try_fold(0_u64, |sum, part| {
            sum.checked_add(part).ok_or(Error::Overflow)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{automatic, manual, Coin, OutPoint, Policy, MAX_MONEY};

    #[test]
    fn hypothetical_change_fee_must_not_reject_a_funded_payment() {
        // Stress the arithmetic directly, independent of the caller's rate limit.
        let rate = FeeRate(MAX_MONEY);
        let coins = [Coin {
            outpoint: OutPoint {
                txid: [0; 32],
                vout: 0,
            },
            value: MAX_MONEY,
            confirmed: true,
            frozen: false,
        }];
        let outputs = [Recipient {
            script: Script::P2TR,
            value: 2_900_000_000_000,
        }; 21];
        assert_eq!(rate.fee_for_weight(4_056), Err(Error::AmountOutOfRange));
        let results = [
            manual(&coins, &outputs, rate),
            automatic(&coins, &outputs, rate, Policy::ConfirmedOnly),
        ];
        for result in results {
            let paid = result.unwrap();
            assert_eq!(paid.weight, 3_884);
            assert_eq!(paid.fee, 2_039_100_000_000_000);
            assert_eq!(paid.change(), None);
            assert_eq!(paid.extra_fee, 0);
        }
    }
}
