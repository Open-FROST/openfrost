//! The FIDO PIN: printable ASCII of 4 to 63 bytes in a fixed wiping buffer.

#[cfg(test)]
mod tests;

use core::fmt;
use ofw_secret::Secret;
use sha2::digest::generic_array::GenericArray;
use sha2::{Digest, Sha256};

use crate::wipe::Wiped;

/// Fewest bytes a FIDO PIN may hold.
pub const MIN_PIN_LEN: usize = 4;

/// Most bytes a FIDO PIN may hold, CTAP 2.1's limit for a PIN's UTF-8 form.
pub const MAX_PIN_LEN: usize = 63;

/// Lowest byte a FIDO PIN may hold (space, 0x20).
pub const MIN_PIN_BYTE: u8 = 0x20;

/// Highest byte a FIDO PIN may hold (tilde, 0x7E).
pub const MAX_PIN_BYTE: u8 = 0x7E;

/// Bytes of SHA-256 that PIN protocol 2 sends, as `LEFT(SHA-256(PIN), 16)`.
pub(crate) const PIN_HASH_LEN: usize = 16;

const SHA256_LEN: usize = 32;

/// This enum names why a FIDO PIN was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinError {
    /// A byte fell outside printable ASCII (0x20 to 0x7E).
    InvalidCharacter,
    /// The PIN holds fewer than 4 bytes.
    TooShort,
    /// The PIN would hold more than 63 bytes.
    TooLong,
}

impl fmt::Display for PinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PinError::InvalidCharacter => "the PIN contains a byte outside printable ASCII",
            PinError::TooShort => "the PIN is shorter than 4 characters",
            PinError::TooLong => "the PIN is longer than 63 characters",
        })
    }
}

impl std::error::Error for PinError {}

/// A security key's FIDO PIN in a fixed 63-byte wiping buffer.
///
/// The caller drops the PIN once the key has granted a token, or when the user leaves the unlock.
/// A PIN kept until then lets a lost tag retry in a new exchange without new typing.
pub struct FidoPin {
    inner: Secret,
}

impl Default for FidoPin {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for FidoPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FidoPin(..)")
    }
}

impl FidoPin {
    /// Allocates an empty fixed 63-byte wiping buffer.
    pub fn new() -> Self {
        Self {
            inner: Secret::with_capacity(MAX_PIN_LEN),
        }
    }

    /// Builds a checked PIN from `bytes`. A refusal wipes the bytes copied so far.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PinError> {
        let mut pin = Self::new();
        for &byte in bytes {
            pin.push(byte)?;
        }
        pin.validate()?;
        Ok(pin)
    }

    /// Appends one printable ASCII byte, refusing any other byte and a 64th byte.
    pub fn push(&mut self, byte: u8) -> Result<(), PinError> {
        if !(MIN_PIN_BYTE..=MAX_PIN_BYTE).contains(&byte) {
            return Err(PinError::InvalidCharacter);
        }
        self.inner.push(byte).map_err(|_| PinError::TooLong)
    }

    /// Checks that the PIN holds at least 4 bytes.
    pub fn validate(&self) -> Result<(), PinError> {
        if self.inner.len() < MIN_PIN_LEN {
            return Err(PinError::TooShort);
        }
        Ok(())
    }

    /// Wipes every byte of the buffer and sets the length to zero.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Returns the number of bytes stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns whether no byte is stored.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Computes `LEFT(SHA-256(PIN), 16)` with the hash state in a wiping guard.
    pub(crate) fn left_hash(&self) -> Result<Secret, PinError> {
        self.validate()?;
        let mut full = Secret::zeroed(SHA256_LEN);
        let mut guard = Wiped::new("PinSha256");
        let hasher = guard.put(Sha256::new());
        Digest::update(hasher, self.inner.as_bytes());
        hasher.finalize_into_reset(GenericArray::from_mut_slice(full.as_mut_bytes()));
        Ok(Secret::from_bytes(&full.as_bytes()[..PIN_HASH_LEN]))
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.inner.record_on_drop()
    }
}
