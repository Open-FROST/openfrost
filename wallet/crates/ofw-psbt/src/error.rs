use std::fmt;

/// Failures never include wallet keys, scripts or untrusted input text.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    /// The descriptor lacks a usable Taproot key, branch or child.
    Descriptor,
    /// The selected coins, amounts, scripts or change disagree.
    Selection,
    /// The trusted snapshot lists an outpoint twice.
    DuplicateCoin,
    /// Extend the descriptor cache through this child before retrying review.
    DeriveFurther {
        /// Branch with incomplete lookahead.
        keychain: ofw_wallet::KeychainKind,
        /// Last required index, inclusive.
        through: u32,
    },
    /// The raw transaction fails wallet validation.
    Transaction,
    /// A money total is out of range or outputs exceed inputs.
    Amount,
    /// The binary or base64 size exceeds its cap.
    TooLarge,
    /// The clipboard text is not canonical padded base64.
    Base64,
    /// Malformed or unsupported PSBT encoding.
    Encoding,
    /// A global extended key belongs to another network family.
    Network,
    /// Missing, contradictory or invalid prevout at this input.
    Prevout(usize),
    /// The wallet script or origin has no eligible coin in this snapshot.
    UnknownCoin(usize),
    /// This coin must be unfrozen in the wallet first.
    Frozen(usize),
    /// This input is already finalized despite spending a wallet coin.
    FinalizedInput(usize),
    /// The input disagrees with the wallet's coin or key-path descriptor.
    WalletInput(usize),
    /// The owned input requires an unsupported signature hash.
    Sighash(usize),
    /// Change is missing, ambiguous or inconsistent with the descriptor.
    Change,
    /// A tree payment claiming a wallet key needs its Taproot internal key.
    MissingTreeInternalKey,
    /// This output pays a retired wallet address.
    RetiredAddress(usize),
    /// A wallet address is repeated or lacks an active receive reservation.
    ReusedAddress(usize),
    /// This output pays an address reserved by an open payment request.
    OpenRequest(usize),
    /// No input belongs to this wallet.
    NoWalletInputs,
    /// Expected one signature for each wallet input in transaction order.
    SignatureCount,
    /// A signature is invalid or conflicts with the existing one at this input.
    Signature(usize),
    /// A foreign input still needs its final spending data.
    IncompleteInput(usize),
    /// Transaction extraction failed, including the library's excessive fee check.
    Extraction,
    /// The node did not confirm acceptance of this exact transaction.
    MempoolAcceptance,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTreeInternalKey => {
                f.write_str("Tree payment is missing PSBT_OUT_TAP_INTERNAL_KEY")
            }
            _ => write!(f, "PSBT error: {self:?}"),
        }
    }
}

impl std::error::Error for Error {}
