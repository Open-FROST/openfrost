//! Public identifiers and wiping secret key newtypes.

use core::fmt;
use ofw_codec::hex;
use ofw_secret::Secret;
use subtle::{Choice, ConstantTimeEq};

/// Byte length of store, slot and binding identifiers.
pub const ID_LEN: usize = 16;

/// Byte length of per-factor salts.
pub const SALT_LEN: usize = 32;

/// Number of leading salt bytes placed in hardware key aliases.
pub(crate) const SALT_PREFIX_LEN: usize = 8;

/// Byte length of symmetric keys, seeds, outputs and P-256 scalars.
pub const KEY_LEN: usize = 32;

/// Byte length of an uncompressed SEC1 P-256 public key.
pub const POINT_LEN: usize = 65;

/// Random 16-byte identifier of one keyslot store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoreId([u8; ID_LEN]);

impl StoreId {
    /// Wraps raw identifier bytes.
    pub const fn new(bytes: [u8; ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Returns the raw identifier bytes.
    pub const fn as_bytes(&self) -> &[u8; ID_LEN] {
        &self.0
    }

    /// Encodes the identifier as 32 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }
}

/// Random 16-byte identifier of one slot inside a store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId([u8; ID_LEN]);

impl SlotId {
    /// Wraps raw slot identifier bytes.
    pub const fn new(bytes: [u8; ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Returns the raw slot identifier bytes.
    pub const fn as_bytes(&self) -> &[u8; ID_LEN] {
        &self.0
    }

    /// Encodes the slot identifier as 32 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }
}

/// Random 16-byte identifier of the phone's chip-binding key, or all zeros on the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BindingId([u8; ID_LEN]);

impl BindingId {
    /// All-zero binding identifier used by desktop keyrings.
    pub const ZERO: Self = Self([0; ID_LEN]);

    /// Wraps raw binding identifier bytes.
    pub const fn new(bytes: [u8; ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Returns the raw binding identifier bytes.
    pub const fn as_bytes(&self) -> &[u8; ID_LEN] {
        &self.0
    }

    /// Returns whether every byte of this binding identifier is zero.
    pub fn is_zero(&self) -> bool {
        self.0 == [0; ID_LEN]
    }

    /// Encodes the binding identifier as 32 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }
}

/// Random 32-byte salt stored in one factor entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Salt([u8; SALT_LEN]);

impl Salt {
    /// Wraps raw salt bytes.
    pub const fn new(bytes: [u8; SALT_LEN]) -> Self {
        Self(bytes)
    }

    /// Returns the raw salt bytes.
    pub const fn as_bytes(&self) -> &[u8; SALT_LEN] {
        &self.0
    }

    /// Encodes the first 8 salt bytes as 16 lowercase hex digits, for hardware key aliases.
    pub fn salt8_hex(&self) -> String {
        hex::encode(&self.0[..SALT_PREFIX_LEN])
    }
}

macro_rules! secret_newtype {
    ($vis:vis struct $name:ident($len:expr), $doc:literal) => {
        #[doc = $doc]
        $vis struct $name(
            Secret,
            #[cfg(test)]
            #[allow(dead_code)]
            crate::wipe::test_hooks::DropTrace,
        );

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }

        #[allow(dead_code)]
        impl $name {
            pub(crate) fn alloc_zeroed() -> Self {
                Self(
                    Secret::zeroed($len),
                    #[cfg(test)]
                    crate::wipe::test_hooks::DropTrace(stringify!($name)),
                )
            }

            pub(crate) fn from_secret(secret: Secret) -> Self {
                debug_assert_eq!(secret.len(), $len);
                Self(
                    secret,
                    #[cfg(test)]
                    crate::wipe::test_hooks::DropTrace(stringify!($name)),
                )
            }

            pub(crate) fn bytes(&self) -> &[u8] {
                self.0.as_bytes()
            }

            pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
                self.0.as_mut_bytes()
            }

            #[cfg(test)]
            pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
                self.0.record_on_drop()
            }
        }
    };
}

secret_newtype!(
    pub struct MasterKey(KEY_LEN),
    "Store master key wrapped to every keyslot, wiped on drop."
);

impl MasterKey {
    pub(crate) fn ct_eq(&self, other: &Self) -> Choice {
        self.bytes().ct_eq(other.bytes())
    }
}

secret_newtype!(
    pub struct StateKey(KEY_LEN),
    "Key derived from the master key to seal the store's state directory, wiped on drop."
);

impl StateKey {
    /// Returns the 32 raw bytes of the state key, for the caller's state sealer.
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes()
    }
}

secret_newtype!(
    pub struct FactorOutput(KEY_LEN),
    "32-byte secret output of one unlock factor, wiped on drop."
);

impl FactorOutput {
    pub(crate) fn secret(&self) -> &Secret {
        &self.0
    }

    /// Allocates a zeroed 32-byte buffer before asking a factor or platform adapter to fill the buffer.
    pub fn zeroed() -> Self {
        Self::alloc_zeroed()
    }

    /// Lends the 32-byte buffer so a platform adapter can write the factor output in place.
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        self.bytes_mut()
    }
}

secret_newtype!(
    pub struct BindingAnswer(KEY_LEN),
    "32-byte secret answer from the phone's chip-binding key, wiped on drop."
);

impl BindingAnswer {
    /// Allocates a zeroed 32-byte buffer before asking the phone keystore to fill the buffer.
    pub fn zeroed() -> Self {
        Self::alloc_zeroed()
    }

    /// Lends the 32-byte buffer so the phone keystore can write the binding answer in place.
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        self.bytes_mut()
    }

    pub(crate) fn ct_eq(&self, other: &Self) -> Choice {
        self.bytes().ct_eq(other.bytes())
    }
}

secret_newtype!(
    pub(crate) struct SlotSeed(KEY_LEN),
    "32-byte seed derived from one slot's factor outputs."
);

secret_newtype!(
    pub(crate) struct SlotSetKey(KEY_LEN),
    "32-byte key derived from the master key and `r` to seal the slot set."
);

secret_newtype!(
    pub(crate) struct SenderSk(KEY_LEN),
    "32-byte P-256 scalar of the store's HPKE sender private key."
);

secret_newtype!(
    pub(crate) struct RecipientPk(POINT_LEN),
    "65-byte SEC1 uncompressed P-256 recipient public key, treated as secret."
);

impl RecipientPk {
    pub(crate) fn ct_eq(&self, other: &Self) -> Choice {
        self.bytes().ct_eq(other.bytes())
    }
}

#[cfg(test)]
mod tests;
