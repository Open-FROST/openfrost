//! Payment permission is separate from ownership, history and label checks.

use bitcoin::{Script, Transaction};
use ofw_script_policy::check_output;

use crate::WalletError;

pub use ofw_script_policy::Refusal as PayRefusal;

/// Checks permission to pay `script`. A disclosed spending script needs its own check.
pub fn check_payable(script: &Script) -> Result<(), WalletError> {
    check_output(script.as_bytes())
        .map(|_| ())
        .map_err(WalletError::PaymentRefused)
}

/// Returns the first refused output of `tx` and its zero-based index for builders,
/// imports and broadcast.
pub fn refuse_unsafe_outputs(tx: &Transaction) -> Result<(), (usize, PayRefusal)> {
    for (index, output) in tx.output.iter().enumerate() {
        check_output(output.script_pubkey.as_bytes()).map_err(|reason| (index, reason))?;
    }
    Ok(())
}
