//! This crate selects coins for one-key Taproot descriptors.
//!
//! Amounts are satoshis. Sizes are weight units unless a name specifies bytes.
//! The caller supplies a snapshot of the wallet and builds the actual transaction.

#![forbid(unsafe_code)]
#![deny(missing_docs, clippy::disallowed_types)]

mod automatic;
pub mod bump;
mod dust;
mod result;
mod search;
mod selection;
mod sweep;
mod weight;

pub use automatic::{automatic, Policy};
pub use dust::{dust_limit, P2TR_DUST};
pub use result::{Flags, Method, Output, Selection, HIGH_FEE_PERCENT};
pub use search::MAX_BNB_STEPS;
pub use selection::manual;
pub use sweep::send_max;
pub use weight::{
    output_weight, transaction_weight, FeeRate, KEY_PATH_INPUT_WEIGHT,
    MAX_SANE_FEERATE_SAT_PER_KVB, P2TR_OUTPUT_WEIGHT, TX_OVERHEAD_WEIGHT,
};

/// The selector allows at most this many weight units under default relay policy.
pub const MAX_STANDARD_TX_WEIGHT: u64 = 400_000;

/// The selector requires at least this many bytes without witness data.
pub const MIN_STANDARD_TX_STRIPPED_BYTES: u64 = 65;

/// The supply limit equals 21 million BTC in satoshis.
pub const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// An outpoint identifies a previous output. Outpoint order breaks equal-value ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutPoint {
    /// The transaction ID uses wire order.
    pub txid: [u8; 32],
    /// Output indices start at zero.
    pub vout: u32,
}

/// Each coin represents a wallet output for a key-path spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coin {
    /// The outpoint identifies the coin.
    pub outpoint: OutPoint,
    /// The coin holds this many satoshis.
    pub value: u64,
    /// The user must unfreeze a frozen coin before spending.
    pub frozen: bool,
    /// This flag records whether the wallet has seen a confirmation.
    pub confirmed: bool,
}

/// The script class and byte length describe the scriptPubKey without its length prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// Native witness programs include P2WPKH and P2TR.
    Witness(u64),
    /// Other scripts include P2PKH and P2SH.
    Legacy(u64),
}

impl Script {
    /// A Taproot output script contains a witness version and a push of a 32-byte key.
    pub const P2TR: Self = Self::Witness(weight::P2TR_SCRIPT_BYTES);

    /// This method counts the script bytes without the length prefix.
    pub const fn byte_len(self) -> u64 {
        match self {
            Self::Witness(len) | Self::Legacy(len) => len,
        }
    }
}

/// Each recipient specifies one payment in the caller's output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipient {
    /// The wallet supplies the script class and length.
    pub script: Script,
    /// The recipient requests this many satoshis.
    pub value: u64,
}

/// These errors explain why the selector cannot build a payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A recipient falls below the default relay dust limit.
    Dust {
        /// The recipient index starts at zero.
        index: usize,
        /// The script requires at least this many satoshis.
        minimum: u64,
    },
    /// The selector needs at least one payment.
    NoRecipients,
    /// The same outpoint appears more than once in the supplied list.
    Duplicate(OutPoint),
    /// The wallet can offer to unfreeze all frozen picks in the user's order.
    Frozen(Vec<OutPoint>),
    /// Selected inputs cannot cover the recipients and the minimum transaction fee.
    Insufficient {
        /// The shortfall includes the fee without change. Automatic selection minimizes the gap.
        shortfall: u64,
    },
    /// The fee rate is zero or exceeds [`MAX_SANE_FEERATE_SAT_PER_KVB`].
    InvalidFeeRate,
    /// A monetary value or total exceeds [`MAX_MONEY`].
    AmountOutOfRange,
    /// Automatic selection would pay more than the cost of change in extra fees.
    ExcessFee {
        /// The first funded prefix would add this many satoshis to the fee.
        extra_fee: u64,
        /// This limit covers the output and a future spend in satoshis.
        change_cost: u64,
    },
    /// The transaction exceeds [`MAX_STANDARD_TX_WEIGHT`].
    TooLarge,
    /// The transaction has fewer than [`MIN_STANDARD_TX_STRIPPED_BYTES`] stripped bytes.
    TooSmall,
    /// A size, count or arithmetic result exceeds its numeric range.
    Overflow,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dust { index, minimum } => {
                write!(f, "recipient {index} needs at least {minimum} satoshis")
            }
            Self::NoRecipients => f.write_str("no recipients"),
            Self::Duplicate(_) => f.write_str("duplicate outpoint"),
            Self::Frozen(_) => f.write_str("unfreeze the selected frozen coins first"),
            Self::Insufficient { shortfall } => write!(f, "missing {shortfall} satoshis"),
            Self::InvalidFeeRate => f.write_str("invalid fee rate"),
            Self::AmountOutOfRange => f.write_str("amount exceeds the money supply"),
            Self::ExcessFee {
                extra_fee,
                change_cost,
            } => {
                write!(
                    f,
                    "extra fee of {extra_fee} satoshis exceeds the change cost of {change_cost}"
                )
            }
            Self::TooLarge => f.write_str("transaction exceeds the standard weight limit"),
            Self::TooSmall => write!(
                f,
                "transaction needs at least {MIN_STANDARD_TX_STRIPPED_BYTES} stripped bytes"
            ),
            Self::Overflow => f.write_str("coin selection arithmetic overflow"),
        }
    }
}

impl std::error::Error for Error {}

fn money(value: u64) -> Result<u64, Error> {
    if value > MAX_MONEY {
        return Err(Error::AmountOutOfRange);
    }
    Ok(value)
}

fn add_money(a: u64, b: u64) -> Result<u64, Error> {
    money(a.checked_add(b).ok_or(Error::Overflow)?)
}
