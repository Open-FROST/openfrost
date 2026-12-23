//! The closed list of Bitcoin scripts OpenFROST accepts for payment.
//!
//! The caller must verify that a disclosed script belongs to the output before checking
//! its form. An output alone cannot reveal a hidden redeem script, witness script or tree.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod opcode;
mod output;
mod script;
mod tapleaf;

pub use output::check_output;
pub use script::{check_redeem_script, check_witness_script};
pub use tapleaf::check_tapleaf;

/// Why a payment is refused. No override exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refusal {
    /// SegWit v2 with a 32-byte program, or a 0xc2 leaf, before a release pins activation.
    NotActiveYet,
    /// Consensus puts no signature check on a spend of this form.
    NoSpendingRules,
    /// A form outside the closed list that the wallet can't check.
    Unsupported,
}

impl Refusal {
    /// The exact text to show. Never add an override beside it.
    pub const fn text(self) -> &'static str {
        match self {
            Self::NotActiveYet => "This address type isn't active on Bitcoin yet. Anyone could take this payment. Ask for another address.",
            Self::NoSpendingRules => "Bitcoin has no spending rules for this address type. Anyone could take this payment. Ask for another address.",
            Self::Unsupported => "OpenFROST Wallet can't check this payment script. The payment could be lost. Ask for another address.",
        }
    }
}

/// A payable output form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputForm {
    /// Pay to a public key hash.
    P2pkh,
    /// Pay to a script hash.
    P2sh,
    /// Native SegWit v0 public key hash.
    V0KeyHash,
    /// Native SegWit v0 script hash.
    V0ScriptHash,
    /// Native SegWit v1 Taproot.
    V1Taproot,
}

/// A disclosed script the wallet recognizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptForm {
    /// P2SH wrapping a SegWit v0 public key hash.
    V0KeyHash,
    /// P2SH wrapping a SegWit v0 script hash.
    V0ScriptHash,
    /// Compressed public keys with CHECKMULTISIG.
    Multisig {
        /// Number of signatures needed.
        required: u8,
        /// Number of public keys.
        keys: u8,
    },
}

/// A disclosed 0xc0 leaf the wallet recognizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafForm {
    /// One key with CHECKSIG.
    SingleKey,
    /// All signatures must pass.
    AllOf {
        /// Number of public keys.
        keys: u8,
    },
    /// CHECKSIGADD with an exact signature count.
    Threshold {
        /// Number of signatures needed.
        required: u8,
        /// Number of public keys.
        keys: u8,
    },
}
