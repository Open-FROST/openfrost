//! This module defines sanitized error values for `ofw-wallet`.

use std::fmt;

use crate::PayRefusal;

/// This explains why a watch-only wallet operation failed.
///
/// No variant stores private keys, descriptors, addresses, or user labels, so formatting an error
/// never exposes wallet metadata in logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalletError {
    /// A network identifier does not match any supported Bitcoin network.
    InvalidNetwork,
    /// A decimal BTC or satoshi amount string breaks the strict grammar.
    InvalidAmount,
    /// A satoshi total or computed fee exceeds `MAX_MONEY`.
    AmountOutOfRange,
    /// A fee rate is zero or exceeds `MAX_MONEY` satoshis per kilovbyte.
    InvalidFeeRate,
    /// A BIP-380 descriptor checksum is malformed or does not match the body.
    InvalidChecksum,
    /// A descriptor breaks the supported watch-only grammar.
    InvalidDescriptor,
    /// The caller supplied private key material where only public keys are allowed.
    PrivateKeyRefused,
    /// A key or address belongs to a different Bitcoin network.
    WrongNetwork,
    /// The configured gap limit is outside the allowed bounds.
    InvalidGapLimit,
    /// A Bitcoin address string is malformed.
    InvalidAddress,
    /// The destination script fails the payment policy.
    PaymentRefused(PayRefusal),
    /// Address derivation reached the per-keychain safety ceiling.
    DerivationLimitReached,
    /// The wallet descriptor has no internal change keychain.
    NoInternalKeychain,
    /// Raw transaction bytes failed consensus decoding or structural checks.
    InvalidTransaction,
    /// A transaction has a 64-byte non-witness base size (CVE-2017-12842).
    Forbidden64ByteTx,
    /// A verified transaction's `compute_txid()` does not match the expected txid.
    TxidMismatch,
    /// A Merkle proof doesn't place the transaction in a block of the verified header chain.
    InvalidMerkleProof,
    /// A checkpoint is not 2016-block aligned or carries an invalid target.
    InvalidCheckpoint,
    /// Raw block header bytes failed consensus decoding or timestamp rules.
    InvalidHeader,
    /// A block header does not link to its expected parent block hash.
    BrokenHeaderChain,
    /// A block header failed Proof-of-Work verification against its target.
    InvalidProofOfWork,
    /// A block header violated network difficulty continuity or 2016-block retarget rules.
    InvalidDifficultyTransition,
    /// A competing fork does not have strictly more cumulative work than the active chain.
    InsufficientChainWork,
    /// A header batch attempted to rewrite or unwind blocks at or below the checkpoint.
    ReorgBelowCheckpoint,
    /// A header batch marked a transaction as trusted, which only the user's own Core node can do.
    UntrustedSource,
    /// A snapshot is malformed, noncanonical, or inconsistent with the wallet.
    InvalidSnapshot,
    /// The complete wallet would exceed the single-snapshot storage limit.
    SnapshotFull,
    /// A `bitcoin:` URI is malformed or repeats a known parameter.
    InvalidUri,
    /// A `bitcoin:` URI contains an unknown `req-*` required parameter.
    UnknownRequiredParam,
    /// A BIP-329 label record is malformed or violates field limits.
    InvalidLabelRecord,
    /// A label exceeds the 64 KiB cap, or a label store exceeds its byte cap.
    LabelTooLarge,
    /// A public wallet card JSON document failed schema or threshold validation.
    InvalidWalletCard,
}

impl WalletError {
    /// Returns the ASD-STE100 description for each error variant.
    fn message(&self) -> &'static str {
        self.format_message()
            .unwrap_or_else(|| self.engine_message())
    }

    /// Returns the description of a payment, snapshot, proof, sync source, BIP-21, BIP-329, or wallet
    /// card error.
    fn format_message(&self) -> Option<&'static str> {
        Some(match self {
            Self::PaymentRefused(refusal) => refusal.text(),
            Self::InvalidSnapshot => "the wallet snapshot isn't valid",
            Self::SnapshotFull => "the wallet exceeds the snapshot size limit",
            Self::InvalidMerkleProof => "the Merkle proof doesn't match the header chain",
            Self::UntrustedSource => "a header batch can't mark a transaction as trusted",
            Self::InvalidUri => "the BIP-21 payment URI isn't valid",
            Self::UnknownRequiredParam => "the BIP-21 URI has an unsupported required parameter",
            Self::InvalidLabelRecord => "the BIP-329 label record isn't valid",
            Self::LabelTooLarge => "the label or the label store exceeds a byte cap",
            Self::InvalidWalletCard => "the public wallet card JSON isn't valid",
            _ => return None,
        })
    }

    /// Returns the description of a descriptor, transaction, or header chain error.
    fn engine_message(&self) -> &'static str {
        match self {
            Self::InvalidNetwork => "the Bitcoin network name isn't valid",
            Self::InvalidAmount => "the bitcoin amount string isn't valid",
            Self::AmountOutOfRange => "the bitcoin amount exceeds MAX_MONEY",
            Self::InvalidFeeRate => "the fee rate is zero or exceeds MAX_MONEY",
            Self::InvalidChecksum => "the descriptor checksum isn't valid",
            Self::InvalidDescriptor => "the watch-only descriptor isn't valid",
            Self::PrivateKeyRefused => "the watch-only wallet refuses private keys",
            Self::WrongNetwork => "the input belongs to a different Bitcoin network",
            Self::InvalidGapLimit => "the gap limit is outside the allowed range",
            Self::InvalidAddress => "the Bitcoin address isn't valid",
            Self::DerivationLimitReached => "address derivation reached the keychain limit",
            Self::NoInternalKeychain => "the descriptor has no internal keychain",
            Self::InvalidTransaction => "the raw Bitcoin transaction isn't valid",
            Self::Forbidden64ByteTx => "the transaction has a forbidden 64-byte base size",
            Self::TxidMismatch => "the transaction hash doesn't match the expected txid",
            Self::InvalidCheckpoint => "the SPV header checkpoint isn't valid",
            Self::InvalidHeader => "the 80-byte block header isn't valid",
            Self::BrokenHeaderChain => "the block header doesn't link to its parent block",
            Self::InvalidProofOfWork => "the block header failed Proof of Work",
            Self::InvalidDifficultyTransition => "the block header failed difficulty checks",
            Self::InsufficientChainWork => "the fork doesn't exceed the active chain work",
            Self::ReorgBelowCheckpoint => "a chain reorg can't unwind below the checkpoint",
            _ => "the wallet input isn't valid",
        }
    }
}

impl fmt::Display for WalletError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for WalletError {}
