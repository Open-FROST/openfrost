//! Transaction summary for the send view.

use crate::{Coin, Error, Recipient, Script};

/// Wallet warning threshold as a percentage of the amount sent to recipients.
pub const HIGH_FEE_PERCENT: u64 = 10;
const PERCENT_SCALE: u64 = 100;

/// Warnings about the final fee. Neither prevents an explicit payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    /// The fee includes at least one extra satoshi because change was dropped.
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

/// An output in transaction order. The wallet provides the corresponding script bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// Script class and length for fee calculation.
    pub script: Script,
    /// Output value in satoshis.
    pub value: u64,
    /// True only for the optional final output back to the wallet.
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

/// How the selected inputs were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// The user's explicit picks.
    Manual,
    /// A subset within the cost of making and spending change.
    BranchAndBound,
    /// The selector adds the largest remaining coin until the payment meets the change rules.
    LargestFirst,
    /// The largest net payment goes to one recipient.
    SendMax,
}

/// A funded transaction in input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The strategy that produced this selection.
    pub method: Method,
    /// Number of branch-and-bound candidates tested.
    pub search_steps: usize,
    /// Send max reports eligible inputs left behind. Other modes report zero.
    pub skipped_inputs: usize,
    /// Each input appears exactly once.
    pub coins: Vec<Coin>,
    /// Satoshis above the target fee because no change was returned.
    pub extra_fee: u64,
    /// Total sent to recipients, excluding fees and change.
    pub sent: u64,
    /// Total satoshis paid to miners.
    pub fee: u64,
    /// Final transaction weight including change when present.
    pub weight: u64,
    /// Recipients in the original order, followed by change if present.
    pub outputs: Vec<Output>,
    /// Fee warnings for the send view.
    pub flags: Flags,
}

impl Selection {
    /// The P2TR change amount, if an output was added.
    pub fn change(&self) -> Option<u64> {
        self.outputs
            .last()
            .filter(|out| out.is_change)
            .map(|out| out.value)
    }
}
