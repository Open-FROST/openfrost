use std::fmt;

/// Failures never include wallet keys, scripts or untrusted input text.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    /// The descriptor lacks a usable Taproot key, origin, branch or child.
    Descriptor,
    /// The selected coins, amounts, scripts or change disagree.
    Selection,
    /// The trusted snapshot lists an outpoint twice.
    DuplicateCoin,
    /// The raw transaction fails wallet validation.
    Transaction,
    /// A money total is out of range or outputs exceed inputs.
    Amount,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PSBT error: {self:?}")
    }
}

impl std::error::Error for Error {}
