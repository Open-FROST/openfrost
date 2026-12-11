//! This module computes and formats Electrum v1.4 scripthashes.

use std::fmt;
use std::str::FromStr;

use ofw_codec::hex;
use sha2::{Digest, Sha256};

use crate::ElectrumError;

/// `ScriptHash` is the reversed 32-byte SHA-256 digest of a Bitcoin locking script.
///
/// Electrum protocol v1.4 indexes scripts by reversing the 32 bytes of `SHA256(scriptPubKey)`
/// and encoding those reversed bytes as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScriptHash([u8; 32]);

impl ScriptHash {
    /// `from_script` hashes `script_pubkey` with SHA-256 and reverses the 32 digest bytes.
    pub fn from_script(script_pubkey: &[u8]) -> Self {
        let mut digest: [u8; 32] = Sha256::digest(script_pubkey).into();
        digest.reverse();
        Self(digest)
    }

    /// `from_bytes` wraps 32 bytes already stored in Electrum reversed scripthash order.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// `as_bytes` returns the 32 bytes in Electrum reversed scripthash order.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// `to_hex` formats the scripthash as 64 lowercase ASCII hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }

    /// `from_hex` decodes 64 ASCII hex digits into a [`ScriptHash`].
    ///
    /// # Errors
    ///
    /// Non-hex characters or any length other than 64 hex digits give [`ElectrumError::Protocol`].
    pub fn from_hex(text: &str) -> Result<Self, ElectrumError> {
        let decoded = hex::decode(text).map_err(|_| ElectrumError::Protocol)?;
        let bytes: [u8; 32] = decoded.try_into().map_err(|_| ElectrumError::Protocol)?;
        Ok(Self(bytes))
    }
}

impl fmt::Debug for ScriptHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ScriptHash({})", self.to_hex())
    }
}

impl fmt::Display for ScriptHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for ScriptHash {
    type Err = ElectrumError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_hex(text)
    }
}
