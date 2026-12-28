//! Keyring binary format types, parser and serializer (design 24).

mod cursor;
mod error;
mod factor;
mod parse;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_params;

pub(crate) use cursor::ArrayWriter;
pub use error::FormatError;
pub use factor::{
    FactorEntry, FactorKind, FactorParams, FidoUv, PasswordParams, SecurityKeyParams,
    ALLOWED_PASSWORD_PARAMS, MAX_FIDO_CRED_ID_LEN, MIN_FIDO_CRED_ID_LEN,
    PASSWORD_ALGORITHM_ARGON2ID, PINNED_ARGON2_LANES, PINNED_ARGON2_MEMORY_KIB,
    PINNED_ARGON2_PASSES, TRANSPORT_NFC, TRANSPORT_USB,
};

use crate::keys::{BindingId, SlotId, StoreId, POINT_LEN};

/// Maximum accepted keyring file size in bytes (192 KiB).
pub const MAX_KEYRING_LEN: usize = 192 * 1024;

/// Four-byte file magic at the start of every keyring.
pub const KEYRING_MAGIC: [u8; 4] = *b"OFKR";

/// Supported keyring format version.
pub const FORMAT_VERSION: u8 = 1;

/// Byte length of the static header `H_s` (bytes `0..87`).
pub const STATIC_HEADER_LEN: usize = 87;

/// Byte length of the full header `H` (bytes `0..120`).
pub const HEADER_LEN: usize = 120;

/// Minimum number of slots in a valid keyring.
pub const MIN_SLOTS: usize = 1;

/// Maximum number of slots in a valid keyring.
pub const MAX_SLOTS: usize = 16;

/// Minimum number of factors in a valid slot.
pub const MIN_FACTORS: usize = 1;

/// Maximum number of factors in a valid slot.
pub const MAX_FACTORS: usize = 7;

/// Maximum number of security key factors allowed in one slot.
pub const MAX_SECURITY_KEYS_PER_SLOT: usize = 4;

/// Byte length of the wrapped master key ciphertext plus Poly1305 tag (`32 + 16`).
pub const WRAP_CT_LEN: usize = 48;

/// Byte length of the per-seal slot-set salt `r`.
pub(crate) const SLOT_SET_R_LEN: usize = 32;

/// Byte length of the ChaCha20-Poly1305 authentication tag on the sealed slot set.
pub(crate) const SLOT_SET_TAG_LEN: usize = 16;

/// Byte length of the fixed slot-set plaintext prefix before per-slot entries.
pub(crate) const SLOT_SET_HEADER_LEN: usize = 66;

/// Byte length of one slot entry inside the slot-set plaintext (`16 + 32 + 65`).
pub(crate) const SLOT_SET_ENTRY_LEN: usize = 113;

/// Exact byte length of the slot-set plaintext for `slot_count` slots.
pub const fn expected_slot_set_plaintext_len(slot_count: usize) -> usize {
    SLOT_SET_HEADER_LEN + SLOT_SET_ENTRY_LEN * slot_count
}

/// Exact byte length of the sealed slot set (`r || ciphertext || tag`) for `slot_count` slots.
pub const fn expected_sealed_slot_set_len(slot_count: usize) -> usize {
    SLOT_SET_R_LEN + expected_slot_set_plaintext_len(slot_count) + SLOT_SET_TAG_LEN
}

/// Target platform encoded in the keyring header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// Android or mobile signer phone (platform code 1).
    Phone,
    /// Desktop wallet (platform code 2).
    Desktop,
    /// Mac signer (platform code 3), pending hardware validation.
    #[cfg(feature = "mac-signer")]
    MacSigner,
}

impl Platform {
    pub(crate) fn max_factors(self) -> usize {
        #[cfg(feature = "mac-signer")]
        if self == Self::MacSigner {
            return MAX_SECURITY_KEYS_PER_SLOT + 2;
        }
        MAX_FACTORS
    }

    pub(crate) fn uses_floor(self) -> bool {
        self != Self::Phone
    }

    /// Signer profiles use the signer RP id and bind every wrap to the chip.
    pub const fn is_signer(self) -> bool {
        match self {
            Self::Phone => true,
            #[cfg(feature = "mac-signer")]
            Self::MacSigner => true,
            Self::Desktop => false,
        }
    }

    /// Wire byte representing this platform in the header.
    pub const fn code(self) -> u8 {
        match self {
            Platform::Phone => 1,
            Platform::Desktop => 2,
            #[cfg(feature = "mac-signer")]
            Platform::MacSigner => 3,
        }
    }

    pub(crate) const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Platform::Phone),
            2 => Some(Platform::Desktop),
            #[cfg(feature = "mac-signer")]
            3 => Some(Platform::MacSigner),
            _ => None,
        }
    }
}

/// One slot record inside the keyring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotRecord {
    /// Random 16-byte slot identifier.
    pub id: SlotId,
    /// Factor entries in canonical `(kind, salt)` order.
    pub entries: Vec<FactorEntry>,
    /// 65-byte uncompressed P-256 HPKE encapsulated key.
    pub enc: [u8; POINT_LEN],
    /// 48-byte HPKE ciphertext and authentication tag sealing the master key.
    pub ct: [u8; WRAP_CT_LEN],
}

impl SlotRecord {
    /// Serializes the slot description `D_i` (`slot_id || factor_count || entries`) as written.
    pub(crate) fn description(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(self.id.as_bytes());
        let count = u8::try_from(self.entries.len()).expect("factor count fits in u8");
        out.push(count);
        for entry in &self.entries {
            entry.write_to(&mut out);
        }
        out
    }

    pub(crate) fn write_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.description());
        out.extend_from_slice(&self.enc);
        out.extend_from_slice(&self.ct);
    }
}

/// Fixed 120-byte keyring header `H`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// Target platform.
    pub platform: Platform,
    /// Random 16-byte store identifier.
    pub store_id: StoreId,
    /// Uncompressed 65-byte P-256 HPKE sender public key.
    pub sender_pk: [u8; POINT_LEN],
    /// Monotonic keyring generation, starting at 1.
    pub generation: u64,
    /// State directory generation named by this keyring, at least 1 and not above `generation`.
    pub state_gen: u64,
    /// Phone chip-binding identifier, or all zero on desktop.
    pub binding_id: BindingId,
    /// Number of slot records in this keyring (1 to 16).
    pub slot_count: u8,
}

impl Header {
    /// Returns the exact 120-byte serialized header `H`.
    pub fn bytes(&self) -> [u8; HEADER_LEN] {
        let mut out = ArrayWriter::new();
        out.put(&KEYRING_MAGIC);
        out.put_byte(FORMAT_VERSION);
        out.put_byte(self.platform.code());
        out.put(self.store_id.as_bytes());
        out.put(&self.sender_pk);
        out.put(&self.generation.to_le_bytes());
        out.put(&self.state_gen.to_le_bytes());
        out.put(self.binding_id.as_bytes());
        out.put_byte(self.slot_count);
        out.finish()
    }

    /// Returns the exact 87-byte static header `H_s` (bytes `0..87` of `H`).
    pub fn static_bytes(&self) -> [u8; STATIC_HEADER_LEN] {
        let full = self.bytes();
        let mut static_hdr = [0u8; STATIC_HEADER_LEN];
        static_hdr.copy_from_slice(&full[..STATIC_HEADER_LEN]);
        static_hdr
    }
}

/// Parsed public contents of one keyring file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyring {
    header: Header,
    slots: Vec<SlotRecord>,
    sealed_slot_set: Vec<u8>,
}

impl Keyring {
    pub(crate) fn from_parts(
        header: Header,
        slots: Vec<SlotRecord>,
        sealed_slot_set: Vec<u8>,
    ) -> Self {
        Self {
            header,
            slots,
            sealed_slot_set,
        }
    }

    /// Parses and validates every field of a keyring file for `expected_platform`.
    ///
    /// Callers must pass this build's own [`Platform`] in `expected_platform`.
    pub fn parse(bytes: &[u8], expected_platform: Platform) -> Result<Self, FormatError> {
        parse::parse_keyring(bytes, expected_platform)
    }

    /// Serializes the keyring back to its exact wire bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.header.bytes());
        for slot in &self.slots {
            slot.write_to(&mut out);
        }
        let set_len = u16::try_from(self.sealed_slot_set.len()).expect("slot set fits in u16");
        out.extend_from_slice(&set_len.to_le_bytes());
        out.extend_from_slice(&self.sealed_slot_set);
        out
    }

    /// Returns the keyring header.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Returns the slot records in strict `slot_id` order.
    pub fn slots(&self) -> &[SlotRecord] {
        &self.slots
    }

    /// Returns the raw sealed slot-set bytes (`r || ciphertext || tag`).
    pub fn sealed_slot_set(&self) -> &[u8] {
        &self.sealed_slot_set
    }
}
