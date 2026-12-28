use crate::{AddressHistory, ChangeReservation, WalletCoin};
use bitcoin::absolute::LockTime;
use bitcoin::{Psbt, Sequence, TxOut};
use ofw_wallet::{DerivationState, KeychainKind};

/// Trusted wallet state and expectations for a single review.
pub struct Import<'a> {
    /// Cache covering the gap past every issued, used or snapshot index.
    pub wallet: &'a DerivationState,
    /// Retired addresses, open requests and payee history for this draft.
    pub history: &'a AddressHistory,
    /// All unspent wallet coins, including frozen coins and this transaction's
    /// own outputs. For a synced payment recheck or a verified replacement,
    /// include the wallet inputs spent only by this payment or its conflicting
    /// versions. Verify each coin and its current policy independently. For a
    /// replacement, omit outputs of the versions being replaced. Only a recheck
    /// matching [`AddressHistory::common_inputs`] exempts this transaction's
    /// own outputs from snapshot retirement.
    pub coins: &'a [WalletCoin],
    /// Warn on any other lock time.
    pub lock_time: LockTime,
    /// Match the active index in [`AddressHistory::reserved_change`].
    /// None forbids change.
    pub change: Option<&'a ChangeReservation>,
}

/// The immutable packet and the review for its wallet inputs.
pub struct Reviewed {
    pub(crate) psbt: Psbt,
    pub(crate) review: Review,
    pub(crate) prevouts: Vec<TxOut>,
}

impl Reviewed {
    /// Original decoded PSBT, including extension maps.
    pub fn psbt(&self) -> &Psbt {
        &self.psbt
    }

    /// Display this summary before signing.
    pub fn review(&self) -> &Review {
        &self.review
    }

    /// Resolved previous outputs in transaction order. Foreign values are untrusted.
    pub fn prevouts(&self) -> &[TxOut] {
        &self.prevouts
    }
}

/// One output to display, with its original transaction position.
pub struct Payment {
    /// Zero-based transaction output index.
    pub vout: usize,
    /// Exact script and amount, even when the script has no address.
    pub output: TxOut,
    /// Match in the wallet's issued range or gap, independent of PSBT hints.
    pub wallet_location: Option<(KeychainKind, u32)>,
}

/// An output whose script matches the verified change child.
pub struct Change {
    /// Transaction output.
    pub payment: Payment,
    /// Verified descriptor child on the change branch.
    pub index: u32,
}

/// Amounts in satoshis and sizes in virtual bytes.
#[derive(Default)]
pub struct Review {
    /// Every output except verified internal change, in transaction order.
    pub recipients: Vec<Payment>,
    /// At most one verified change output.
    pub change: Option<Change>,
    /// Stated inputs less outputs. Wallet signatures bind every amount.
    /// Without wallet inputs the fee is unverified. See [`Warning::UnverifiedFee`].
    pub fee: u64,
    /// Expected signed size. See [`Warning::EstimatedRate`].
    pub vbytes: u64,
    /// Satoshis per 1,000 virtual bytes rounded down.
    pub fee_rate_sat_per_kvb: u64,
    /// Input positions in the required signature order.
    pub owned_inputs: Vec<usize>,
    /// All deviations to show during review.
    pub warnings: Vec<Warning>,
}

/// Conditions the caller must surface in the send review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// A foreign input at this position contributes an unverified amount.
    ForeignInput(usize),
    /// Show “Other inputs not checked” once for the transaction.
    OtherInputsNotChecked,
    /// No wallet signature will bind the stated prevout amounts.
    UnverifiedFee,
    /// The fee rate uses standard input sizes for other parties' inputs.
    EstimatedRate,
    /// Number of global extended keys, proprietary fields and unknown fields.
    ExtraGlobals(usize),
    /// Proprietary or unknown fields on this input.
    InputExtensions(usize),
    /// Proprietary or unknown fields on this output.
    OutputExtensions(usize),
    /// The wallet paid this address before.
    PaidBefore(usize),
    /// Another output in this transaction pays the same address.
    DuplicatePayment(usize),
    /// Another open draft pays this address.
    OtherDraft(usize),
    /// Unexpected transaction version.
    Version(i32),
    /// The actual lock time differs from the wallet's expected value.
    LockTime(LockTime),
    /// The sequence at this position differs from the builder's sequence.
    Sequence(usize, Sequence),
    /// Fee exceeds the selector's warning threshold.
    HighFee,
    /// This input already carries a key-path signature.
    ExistingSignature(usize),
}
