//! Checked calls to the phone's hardware keystore.

use crate::platform::{KeyError, Keystore};

/// The fill of an answer buffer before the first of two calls that must agree.
pub(crate) const FILL_LOW: u8 = 0x00;

/// The fill of an answer buffer before the second call, and before every unlock's call.
///
/// An adapter that leaves bytes unwritten gives different answers from the two fills, so the
/// enrollment round trip and the binding double query catch it.
pub(crate) const FILL_HIGH: u8 = 0xFF;

/// Fills `out` with `fill`, asks `alias` for its answer to `message`, and refuses a blank answer.
///
/// HMAC-SHA256 gives 32 zero bytes with probability 2^-256, so an all-zero `out` means the adapter
/// zeroed or never wrote the buffer, and the call fails with [`KeyError::BlankAnswer`].
pub(crate) fn answer_checked(
    keystore: &mut dyn Keystore,
    alias: &str,
    message: &[u8],
    out: &mut [u8],
    fill: u8,
) -> Result<(), KeyError> {
    out.fill(fill);
    keystore.answer(alias, message, out)?;
    check_answer(out)
}

pub(crate) fn check_answer(out: &[u8]) -> Result<(), KeyError> {
    // The fold reads every byte, so the time taken doesn't depend on where a nonzero byte sits.
    if out.iter().fold(0u8, |acc, b| acc | b) == 0 {
        return Err(KeyError::BlankAnswer);
    }
    Ok(())
}

/// Deletes `alias` from `keystore`, treating [`KeyError::NotFound`] as already deleted.
pub(crate) fn delete_alias_if_present(
    keystore: &mut dyn Keystore,
    alias: &str,
) -> Result<(), KeyError> {
    match keystore.delete(alias) {
        Ok(()) | Err(KeyError::NotFound) => Ok(()),
        Err(err) => Err(err),
    }
}
