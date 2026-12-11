//! Printable-ASCII password buffer and Argon2id derivation with guarded working memory.

#[cfg(test)]
mod tests;

use argon2::{Algorithm, Argon2, AssociatedData, Block, ParamsBuilder, Version};
use core::fmt;
use ofw_secret::Secret;
use zeroize::Zeroize;

use crate::format::PasswordParams;
use crate::keys::{FactorOutput, Salt};

/// Minimum allowed password length in bytes.
pub const MIN_PASSWORD_LEN: usize = 8;

/// Maximum allowed password length in bytes.
pub const MAX_PASSWORD_LEN: usize = 64;

/// Lowest allowed printable ASCII byte (space, 0x20).
pub const MIN_PASSWORD_BYTE: u8 = 0x20;

/// Highest allowed printable ASCII byte (tilde, 0x7E).
pub const MAX_PASSWORD_BYTE: u8 = 0x7E;

/// Error returned when building, checking or deriving from a [`Password`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordError {
    /// A byte fell outside printable ASCII (`0x20..=0x7E`).
    InvalidCharacter,
    /// Password has fewer than 8 bytes.
    TooShort,
    /// Password would exceed 64 bytes.
    TooLong,
    /// Argon2id parameters are outside this build's accepted table.
    UnsupportedParams,
    /// Argon2id computation failed.
    KdfFailed,
}

impl fmt::Display for PasswordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PasswordError::InvalidCharacter => {
                "the password contains a byte outside printable ASCII"
            }
            PasswordError::TooShort => "the password is shorter than the minimum length",
            PasswordError::TooLong => "the password exceeds the maximum length",
            PasswordError::UnsupportedParams => "the password parameters are not supported",
            PasswordError::KdfFailed => "the password derivation failed",
        })
    }
}

impl std::error::Error for PasswordError {}

/// Fixed 64-byte wiping buffer for a printable-ASCII app or wallet password.
pub struct Password {
    inner: Secret,
}

impl Default for Password {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

impl Password {
    /// Allocates an empty fixed 64-byte wiping password buffer.
    pub fn new() -> Self {
        Self {
            inner: Secret::with_capacity(MAX_PASSWORD_LEN),
        }
    }

    /// Builds a validated password from `bytes`, wiping partial bytes if any check fails.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PasswordError> {
        let mut pwd = Self::new();
        for &byte in bytes {
            pwd.push(byte)?;
        }
        pwd.validate()?;
        Ok(pwd)
    }

    /// Appends one printable ASCII byte (`0x20..=0x7E`), refusing invalid bytes and a 65th byte.
    pub fn push(&mut self, byte: u8) -> Result<(), PasswordError> {
        if !(MIN_PASSWORD_BYTE..=MAX_PASSWORD_BYTE).contains(&byte) {
            return Err(PasswordError::InvalidCharacter);
        }
        self.inner.push(byte).map_err(|_| PasswordError::TooLong)
    }

    /// Checks that the buffer holds at least 8 bytes.
    pub fn validate(&self) -> Result<(), PasswordError> {
        if self.inner.len() < MIN_PASSWORD_LEN {
            return Err(PasswordError::TooShort);
        }
        Ok(())
    }

    /// Wipes every byte of the backing buffer and resets the length to zero.
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Returns the number of bytes currently stored.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns whether zero bytes are stored.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.inner.as_bytes()
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.inner.record_on_drop()
    }
}

/// Argon2 working memory allocated once and zeroized block by block on drop.
struct GuardedBlocks(Vec<Block>);

impl GuardedBlocks {
    fn new(count: usize) -> Self {
        Self(vec![Block::new(); count])
    }

    fn as_mut_slice(&mut self) -> &mut [Block] {
        &mut self.0
    }
}

impl Drop for GuardedBlocks {
    fn drop(&mut self) {
        for block in &mut self.0 {
            block.zeroize();
        }
        #[cfg(test)]
        {
            let all_zero = self
                .0
                .iter()
                .all(|block| block.as_ref().iter().all(|&word| word == 0));
            crate::wipe::test_hooks::record("Argon2Blocks", self.0.len(), all_zero);
        }
        self.0.clear();
    }
}

/// Derives the 32-byte password factor output for `password`, `salt` and `params`.
pub(crate) fn derive_password_output(
    password: &Password,
    salt: Salt,
    params: PasswordParams,
) -> Result<FactorOutput, PasswordError> {
    password.validate()?;
    if !params.is_allowed() {
        return Err(PasswordError::UnsupportedParams);
    }
    let mut output = FactorOutput::zeroed();
    argon2id_into(
        password.as_bytes(),
        salt.as_bytes(),
        params.memory_kib,
        params.passes,
        params.lanes,
        None,
        None,
        output.as_mut_bytes(),
    )?;
    Ok(output)
}

/// Runs Argon2id v0x13 with guarded working memory and optional secret and associated data.
#[allow(clippy::too_many_arguments)]
pub(crate) fn argon2id_into(
    password: &[u8],
    salt: &[u8],
    memory_kib: u32,
    passes: u32,
    lanes: u32,
    secret: Option<&[u8]>,
    associated_data: Option<&[u8]>,
    out: &mut [u8],
) -> Result<(), PasswordError> {
    let params = build_argon2_params(memory_kib, passes, lanes, out.len(), associated_data)?;
    let block_count = params.block_count();
    let argon2 = build_argon2(secret, params)?;
    let mut blocks = GuardedBlocks::new(block_count);
    argon2
        .hash_password_into_with_memory(password, salt, out, blocks.as_mut_slice())
        .map_err(|_| PasswordError::KdfFailed)
}

fn build_argon2_params(
    memory_kib: u32,
    passes: u32,
    lanes: u32,
    output_len: usize,
    associated_data: Option<&[u8]>,
) -> Result<argon2::Params, PasswordError> {
    let mut builder = ParamsBuilder::new();
    builder
        .m_cost(memory_kib)
        .t_cost(passes)
        .p_cost(lanes)
        .output_len(output_len);
    if let Some(ad) = associated_data.filter(|slice| !slice.is_empty()) {
        let data = AssociatedData::new(ad).map_err(|_| PasswordError::KdfFailed)?;
        builder.data(data);
    }
    builder.build().map_err(|_| PasswordError::KdfFailed)
}

fn build_argon2<'a>(
    secret: Option<&'a [u8]>,
    params: argon2::Params,
) -> Result<Argon2<'a>, PasswordError> {
    match secret.filter(|slice| !slice.is_empty()) {
        Some(key) => Argon2::new_with_secret(key, Algorithm::Argon2id, Version::V0x13, params)
            .map_err(|_| PasswordError::KdfFailed),
        None => Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params)),
    }
}
