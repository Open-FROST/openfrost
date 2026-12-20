//! Deterministic coin selection for one-key Taproot descriptors.
//!
//! Amounts are satoshis. Sizes are weight units unless a name specifies bytes.
//! The caller supplies a snapshot of the wallet and builds the actual transaction.

#![forbid(unsafe_code)]
#![deny(missing_docs, clippy::disallowed_types)]

mod automatic;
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

/// The supply limit of 21 million BTC in satoshis.
pub const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// Identifies a previous transaction output. Ordering breaks equal-value ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutPoint {
    /// Transaction ID bytes in wire order.
    pub txid: [u8; 32],
    /// Zero-based output index.
    pub vout: u32,
}

/// A wallet output eligible for a key-path spend, subject to its flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coin {
    /// Identity of the output.
    pub outpoint: OutPoint,
    /// Face value in satoshis.
    pub value: u64,
    /// Spending requires a separate unfreeze action.
    pub frozen: bool,
    /// Whether the wallet has seen a confirmation.
    pub confirmed: bool,
}

/// Classification and byte length of the actual scriptPubKey, excluding its length prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// A native witness program such as P2WPKH or P2TR.
    Witness(u64),
    /// A non-witness output such as P2PKH or P2SH.
    Legacy(u64),
}

impl Script {
    /// A witness version and a push of a 32-byte Taproot output key.
    pub const P2TR: Self = Self::Witness(weight::P2TR_SCRIPT_BYTES);

    /// Length of the script alone.
    pub const fn byte_len(self) -> u64 {
        match self {
            Self::Witness(len) | Self::Legacy(len) => len,
        }
    }
}

/// A payment supplied in the caller's intended output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipient {
    /// Script type and length supplied by the wallet.
    pub script: Script,
    /// Requested value in satoshis.
    pub value: u64,
}

/// Reasons the wallet cannot construct a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A recipient falls below the default relay dust limit.
    Dust {
        /// Zero-based index in the recipient list.
        index: usize,
        /// Minimum value in satoshis for that script.
        minimum: u64,
    },
    /// At least one payment is required.
    NoRecipients,
    /// The same outpoint appears more than once in the supplied list.
    Duplicate(OutPoint),
    /// All frozen picks in the user's order, for a separate unfreeze action.
    Frozen(Vec<OutPoint>),
    /// Selected inputs cannot cover the recipients and the minimum transaction fee.
    Insufficient {
        /// Missing satoshis at the current input count, with a minimum of one input.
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
    /// A size, count or arithmetic result failed to fit.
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
