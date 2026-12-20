//! The send view uses the transaction summary to display outputs and fee warnings.

use crate::{Coin, Error, Recipient, Script};

/// The wallet compares the fee with this percentage of the total payment.
pub const HIGH_FEE_PERCENT: u64 = 10;
const PERCENT_SCALE: u64 = 100;

/// These fee warnings let the caller review a payment before signing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    /// The fee includes at least one extra satoshi because the selector dropped change.
    pub dropped_change: bool,
    /// The fee exceeds [`HIGH_FEE_PERCENT`] percent of the payments, excluding change.
    pub high_fee: bool,
}

impl Flags {
    pub(crate) fn new(fee: u64, extra: u64, sent: u64) -> Result<Self, Error> {
        let scaled = fee.checked_mul(PERCENT_SCALE).ok_or(Error::Overflow)?;
        let threshold = sent.checked_mul(HIGH_FEE_PERCENT).ok_or(Error::Overflow)?;
        Ok(Self {
            dropped_change: extra != 0,
            high_fee: scaled > threshold,
        })
    }
}

/// Each entry describes one output in transaction order. The wallet supplies its script bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// The fee calculation uses the script class and length.
    pub script: Script,
    /// The output pays this many satoshis.
    pub value: u64,
    /// Only the optional final output can return change to the wallet.
    pub is_change: bool,
}

impl Output {
    pub(crate) fn list(recipients: &[Recipient], change: Option<u64>) -> Vec<Self> {
        let mut outputs: Vec<_> = recipients
            .iter()
            .map(|r| Self {
                script: r.script,
                value: r.value,
                is_change: false,
            })
            .collect();
        if let Some(value) = change {
            outputs.push(Self {
                script: Script::P2TR,
                value,
                is_change: true,
            });
        }
        outputs
    }
}

/// The method identifies how the selector chose the inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// The user picks the inputs.
    Manual,
    /// The search finds a subset within the cost of making and spending change.
    BranchAndBound,
    /// The selector adds the largest remaining coin until the payment meets the change rules.
    LargestFirst,
    /// The largest net payment goes to one recipient.
    SendMax,
}

/// The selection describes a funded payment in transaction order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The method records the selection strategy.
    pub method: Method,
    /// This count records how many candidates the search tested.
    pub search_steps: usize,
    /// Send max counts the eligible inputs that remain unspent. Other modes report zero.
    pub skipped_inputs: usize,
    /// Each input appears exactly once.
    pub coins: Vec<Coin>,
    /// Dropping change adds this many satoshis to the target fee.
    pub extra_fee: u64,
    /// The payment total excludes fees and change.
    pub sent: u64,
    /// Miners receive this many satoshis.
    pub fee: u64,
    /// The final weight includes any change output.
    pub weight: u64,
    /// The outputs keep recipient order and put change last.
    pub outputs: Vec<Output>,
    /// The send view uses these flags to warn about fees.
    pub flags: Flags,
}

impl Selection {
    /// This method returns the P2TR change amount when the transaction includes change.
    pub fn change(&self) -> Option<u64> {
        self.outputs
            .last()
            .filter(|out| out.is_change)
            .map(|out| out.value)
    }
}
