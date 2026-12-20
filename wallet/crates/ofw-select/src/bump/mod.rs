//! The wallet can raise a fee through a replacement or a child transaction.
//! The caller supplies a consistent wallet snapshot and retains the actual scripts.

mod child;
mod funding;
mod replacement;
mod result;

pub use child::{cpfp, DEFAULT_MIN_RELAY_SAT_PER_KVB};
pub use replacement::{
    rbf, Descendant, Original, DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB, MAX_EVICTIONS,
};
pub use result::{Bump, BumpKind, EffectiveRate};

use crate::weight::WU_PER_BYTE;
use crate::{money, Error, MAX_STANDARD_TX_WEIGHT};
use std::fmt;

/// Each unconfirmed transaction contributes its fee and weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxFee {
    /// The transaction pays this many satoshis to miners.
    pub fee: u64,
    /// The signed transaction weighs this many weight units.
    pub weight: u64,
}

impl TxFee {
    fn validate(self) -> Result<(), BumpError> {
        money(self.fee)?;
        if self.weight == 0 || self.weight > MAX_STANDARD_TX_WEIGHT {
            return Err(BumpError::InvalidWeight);
        }
        Ok(())
    }

    fn vbytes(self) -> u64 {
        self.weight.div_ceil(WU_PER_BYTE)
    }
}

/// Bitcoin Core 30.0 limits the child and its unconfirmed ancestors to 101 kvB.
pub const MAX_PACKAGE_VBYTES: u64 = 101_000;

/// The parent version determines which child versions can enter the mempool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxVersion {
    /// Version 1 allows a version 2 child.
    V1 = 1,
    /// Version 2 allows a version 2 child.
    V2 = 2,
    /// Version 3 requires a version 3 child under TRUC policy.
    V3 = 3,
}

/// The node may charge more virtual bytes for a parent with many signature operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parent {
    /// Use the version in the signed parent transaction.
    pub version: TxVersion,
    /// The unconfirmed transaction's fee and signed weight.
    pub tx: TxFee,
    /// Use the virtual size reported by the node's mempool entry.
    pub vbytes: u64,
}

impl Parent {
    fn package_vbytes(self, child_weight: u64) -> Result<u64, BumpError> {
        self.vbytes
            .checked_add(child_weight.div_ceil(WU_PER_BYTE))
            .ok_or(BumpError::PackageTooLarge)
    }
}

/// The caller can distinguish invalid requests from funding and relay limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BumpError {
    /// The underlying selection or arithmetic check failed.
    Selection(Error),
    /// A supplied transaction has zero weight or exceeds the standard weight limit.
    InvalidWeight,
    /// The parent's mempool size conflicts with its weight or version limit.
    InvalidParentSize,
    /// A version 3 child would exceed the TRUC child size limit.
    TrucChildTooLarge,
    /// A descendant's virtual size conflicts with its weight or standard size limit.
    InvalidDescendantSize,
    /// The parent and child together exceed the ancestor size limit.
    PackageTooLarge,
    /// The inputs, fee, weight and implied change cannot describe this payment.
    InvalidOriginal,
    /// The parent output already has a confirmation.
    ConfirmedParent,
    /// The parent output and any eligible additions cannot fund a spendable child.
    OutputTooSmall {
        /// The child needs these additional satoshis for its fee and the minimum output.
        shortfall: u64,
    },
    /// The replacement would remove too many transactions.
    TooManyEvictions {
        /// This count includes the original payment.
        count: usize,
    },
    /// Available coins cannot fund the replacement.
    NoCoins {
        /// The candidate lacks this many satoshis.
        shortfall: u64,
    },
}

impl From<Error> for BumpError {
    fn from(error: Error) -> Self {
        Self::Selection(error)
    }
}

impl fmt::Display for BumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Selection(error) => error.fmt(f),
            Self::InvalidWeight => f.write_str("The transaction weight is invalid."),
            Self::InvalidParentSize => f.write_str("The parent virtual size is invalid."),
            Self::TrucChildTooLarge => f.write_str("The child exceeds the TRUC size limit."),
            Self::InvalidDescendantSize => f.write_str("The descendant virtual size is invalid."),
            Self::PackageTooLarge => {
                f.write_str("The parent and child exceed the package size limit.")
            }
            Self::InvalidOriginal => f.write_str("The original payment details disagree."),
            Self::ConfirmedParent => f.write_str("The parent already has a confirmation."),
            Self::OutputTooSmall { shortfall } => {
                write!(f, "The child needs {shortfall} more satoshis.")
            }
            Self::TooManyEvictions { count } => {
                write!(f, "The replacement would evict {count} transactions.")
            }
            Self::NoCoins { shortfall } => {
                write!(f, "The replacement needs {shortfall} more satoshis.")
            }
        }
    }
}

impl std::error::Error for BumpError {}
