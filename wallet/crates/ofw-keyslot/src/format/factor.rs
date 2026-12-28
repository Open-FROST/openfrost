//! Factor kinds, parameters and entries inside a keyring slot record.

use super::Platform;
use crate::keys::{Salt, ID_LEN, POINT_LEN};

/// Byte length of the password factor parameters (`1 + 4 + 4 + 4`).
pub(crate) const PASSWORD_PARAMS_LEN: usize = 13;

/// Fixed prefix length of security key parameters before the credential id bytes.
pub(crate) const FIDO_PARAMS_FIXED_LEN: usize = 85;

/// Minimum byte length of a FIDO credential id.
pub const MIN_FIDO_CRED_ID_LEN: usize = 1;

/// Maximum byte length of a FIDO credential id.
pub const MAX_FIDO_CRED_ID_LEN: usize = 1023;

/// Algorithm code for Argon2id version 0x13 in password factor parameters.
pub const PASSWORD_ALGORITHM_ARGON2ID: u8 = 1;

/// Pinned Argon2id memory cost in KiB (64 MiB, RFC 9106 second recommendation).
pub const PINNED_ARGON2_MEMORY_KIB: u32 = 65_536;

/// Pinned Argon2id pass count (RFC 9106 second recommendation).
pub const PINNED_ARGON2_PASSES: u32 = 3;

/// Pinned Argon2id lane count (RFC 9106 second recommendation).
pub const PINNED_ARGON2_LANES: u32 = 4;

/// Transport bit for NFC security keys.
pub const TRANSPORT_NFC: u8 = 0x01;

/// Transport bit for USB security keys.
pub const TRANSPORT_USB: u8 = 0x02;

/// Bitmask of every valid security key transport flag.
pub(crate) const TRANSPORTS_MASK: u8 = TRANSPORT_NFC | TRANSPORT_USB;

/// Table of password parameter sets accepted by this build.
pub const ALLOWED_PASSWORD_PARAMS: [PasswordParams; 1] = [PasswordParams::PINNED];

/// One-byte factor kind code defined in design 24.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FactorKind {
    /// Phone lock-screen credential StrongBox key (0x01).
    PhonePin,
    /// Phone Class 3 biometric StrongBox key (0x02).
    Fingerprint,
    /// Argon2id password factor (0x03).
    Password,
    /// FIDO2 CTAP 2.1 `hmac-secret` security key (0x04).
    SecurityKey,
    /// macOS Secure Enclave Touch ID key (0x05).
    TouchId,
    /// Operating-system keychain secret (0x06).
    Keychain,
}

impl FactorKind {
    /// Wire byte representing this factor kind.
    pub const fn code(self) -> u8 {
        match self {
            FactorKind::PhonePin => 0x01,
            FactorKind::Fingerprint => 0x02,
            FactorKind::Password => 0x03,
            FactorKind::SecurityKey => 0x04,
            FactorKind::TouchId => 0x05,
            FactorKind::Keychain => 0x06,
        }
    }

    pub(crate) const fn from_code(code: u8) -> Option<Self> {
        match code {
            0x01 => Some(FactorKind::PhonePin),
            0x02 => Some(FactorKind::Fingerprint),
            0x03 => Some(FactorKind::Password),
            0x04 => Some(FactorKind::SecurityKey),
            0x05 => Some(FactorKind::TouchId),
            0x06 => Some(FactorKind::Keychain),
            _ => None,
        }
    }

    /// Returns whether this factor kind may appear in a keyring for `platform`.
    pub const fn allowed_on(self, platform: Platform) -> bool {
        match platform {
            #[cfg(feature = "mac-signer")]
            Platform::MacSigner => {
                matches!(self, Self::Password | Self::SecurityKey | Self::TouchId)
            }
            Platform::Phone => !matches!(self, FactorKind::TouchId | FactorKind::Keychain),
            Platform::Desktop => !matches!(self, FactorKind::PhonePin | FactorKind::Fingerprint),
        }
    }
}

/// Parameters stored in a password factor entry (kind 0x03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordParams {
    /// KDF algorithm code (1 for Argon2id v0x13).
    pub algorithm: u8,
    /// Memory cost in KiB.
    pub memory_kib: u32,
    /// Number of Argon2id passes.
    pub passes: u32,
    /// Number of Argon2id lanes.
    pub lanes: u32,
}

impl PasswordParams {
    /// Pinned format 1 parameter set (Argon2id v0x13, 64 MiB, 3 passes, 4 lanes).
    pub const PINNED: Self = Self {
        algorithm: PASSWORD_ALGORITHM_ARGON2ID,
        memory_kib: PINNED_ARGON2_MEMORY_KIB,
        passes: PINNED_ARGON2_PASSES,
        lanes: PINNED_ARGON2_LANES,
    };

    /// Returns whether this parameter set is in [`ALLOWED_PASSWORD_PARAMS`].
    pub fn is_allowed(self) -> bool {
        ALLOWED_PASSWORD_PARAMS.contains(&self)
    }
}

/// User-verification setting recorded for a security key factor (kind 0x04).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FidoUv {
    /// User verification off (code 0).
    Off,
    /// User verification by FIDO PIN (code 1).
    Pin,
    /// User verification by built-in authenticator biometric (code 2).
    BuiltIn,
}

impl FidoUv {
    /// Wire byte for this UV setting.
    pub const fn code(self) -> u8 {
        match self {
            FidoUv::Off => 0,
            FidoUv::Pin => 1,
            FidoUv::BuiltIn => 2,
        }
    }

    pub(crate) const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(FidoUv::Off),
            1 => Some(FidoUv::Pin),
            2 => Some(FidoUv::BuiltIn),
            _ => None,
        }
    }
}

/// Parameters stored in a security key factor entry (kind 0x04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityKeyParams {
    /// Recorded user-verification mode.
    pub uv: FidoUv,
    /// Transport bitmask (bit 0 NFC, bit 1 USB).
    pub transports: u8,
    /// 16-byte authenticator AAGUID claim.
    pub aaguid: [u8; ID_LEN],
    /// Uncompressed 65-byte P-256 credential public key.
    pub credential_pk: [u8; POINT_LEN],
    /// Raw WebAuthn credential identifier (1 to 1,023 bytes).
    pub credential_id: Vec<u8>,
}

/// Parsed parameters of one factor entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactorParams {
    /// Empty parameters (phone PIN, fingerprint or keychain).
    None,
    /// Argon2id parameters (password).
    Password(PasswordParams),
    /// FIDO2 security key parameters.
    SecurityKey(SecurityKeyParams),
    /// Secure Enclave P-256 public key (Touch ID).
    TouchId {
        /// Uncompressed 65-byte P-256 Enclave public key.
        enclave_pk: [u8; POINT_LEN],
    },
}

/// One factor entry inside a slot record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactorEntry {
    /// Factor kind.
    pub kind: FactorKind,
    /// Random 32-byte salt for this factor in this slot.
    pub salt: Salt,
    /// Kind-specific public parameters.
    pub params: FactorParams,
}

impl FactorEntry {
    pub(crate) fn write_to(&self, out: &mut Vec<u8>) {
        out.push(self.kind.code());
        out.extend_from_slice(self.salt.as_bytes());
        let params = encode_params(&self.params);
        let len = u16::try_from(params.len()).expect("encoded params fit in u16");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&params);
    }
}

fn encode_params(params: &FactorParams) -> Vec<u8> {
    match params {
        FactorParams::None => Vec::new(),
        FactorParams::Password(p) => {
            let mut out = Vec::with_capacity(PASSWORD_PARAMS_LEN);
            out.push(p.algorithm);
            out.extend_from_slice(&p.memory_kib.to_le_bytes());
            out.extend_from_slice(&p.passes.to_le_bytes());
            out.extend_from_slice(&p.lanes.to_le_bytes());
            out
        }
        FactorParams::SecurityKey(fido) => {
            let mut out = Vec::with_capacity(FIDO_PARAMS_FIXED_LEN + fido.credential_id.len());
            out.push(fido.uv.code());
            out.push(fido.transports);
            out.extend_from_slice(&fido.aaguid);
            out.extend_from_slice(&fido.credential_pk);
            let id_len =
                u16::try_from(fido.credential_id.len()).expect("credential id fits in u16");
            out.extend_from_slice(&id_len.to_le_bytes());
            out.extend_from_slice(&fido.credential_id);
            out
        }
        FactorParams::TouchId { enclave_pk } => enclave_pk.to_vec(),
    }
}
