//! Error type for keyring parsing.

use core::fmt;

/// Failure while parsing a keyring file, naming only the field and problem, never a file value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// Input exceeds the 192 KiB keyring size cap.
    FileTooLarge,
    /// Input ended before the 120-byte header finished.
    TruncatedHeader,
    /// The `magic` field is not `OFKR`.
    BadMagic,
    /// The `format` field is not format version 1.
    UnsupportedFormat,
    /// The `platform` field holds an unknown code.
    UnknownPlatform,
    /// The `platform` field does not match the expected platform.
    WrongPlatform,
    /// The `sender_pk` field is not a valid uncompressed P-256 point.
    InvalidSenderKey,
    /// The `generation` field is zero.
    ZeroGeneration,
    /// The `state_gen` field is zero.
    ZeroStateGen,
    /// The `state_gen` field is greater than `generation`.
    StateGenAboveGeneration,
    /// The `binding_id` field is nonzero in a desktop keyring.
    NonZeroDesktopBindingId,
    /// Mac signer stores require a nonzero binding id.
    #[cfg(feature = "mac-signer")]
    ZeroMacBindingId,
    /// The `slot_count` field is outside `1..=16`.
    BadSlotCount,
    /// Input ended before a slot record finished.
    TruncatedSlot,
    /// Slot records are not strictly increasing by `slot_id`.
    SlotOrder,
    /// The `factor_count` field is outside `1..=7`.
    BadFactorCount,
    /// Input ended before a factor entry finished.
    TruncatedFactor,
    /// A factor entry holds an unknown `kind` byte.
    UnknownFactorKind,
    /// A factor `kind` is not allowed on this platform.
    DisallowedFactorForPlatform,
    /// A slot holds more than one factor of a single-use kind.
    DuplicateFactorKind,
    /// A slot holds more than four security key factors.
    TooManySecurityKeys,
    /// Factor entries are not strictly increasing by `(kind, salt)`.
    FactorOrder,
    /// A factor entry's `params_len` does not match its kind or inner lengths.
    BadParamsLength,
    /// A password factor names an unsupported algorithm code.
    UnsupportedPasswordAlgorithm,
    /// A password factor's Argon2id cost parameters are outside the build's table.
    UnsupportedPasswordParams,
    /// A security key factor holds an invalid `uv` code.
    InvalidFidoUv,
    /// A security key factor holds an invalid `transports` bitmask.
    InvalidFidoTransports,
    /// A security key factor's `credential_pk` is not a valid uncompressed P-256 point.
    InvalidFidoCredentialKey,
    /// A security key factor's `credential_id_len` is outside `1..=1023`.
    BadFidoCredentialIdLength,
    /// A Touch ID factor's `enclave_pk` is not a valid uncompressed P-256 point.
    InvalidTouchIdKey,
    /// A slot record's `enc` field is not a valid uncompressed P-256 point.
    InvalidEncappedKey,
    /// Input ended before the sealed slot set finished.
    TruncatedSlotSet,
    /// The `slot_set_len` field does not equal the exact length for `slot_count`.
    BadSlotSetLength,
    /// Extra bytes appear after the sealed slot set.
    TrailingBytes,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FormatError::FileTooLarge => "the keyring exceeds the maximum file size",
            FormatError::TruncatedHeader => "the keyring header is truncated",
            FormatError::BadMagic => "the magic field does not match the keyring header",
            FormatError::UnsupportedFormat => "the format field holds an unsupported version",
            FormatError::UnknownPlatform => "the platform field holds an unknown platform",
            FormatError::WrongPlatform => "the platform field does not match this platform",
            FormatError::InvalidSenderKey => "the sender_pk field is not a valid curve point",
            FormatError::ZeroGeneration => "the generation field must be nonzero",
            FormatError::ZeroStateGen => "the state_gen field must be nonzero",
            FormatError::StateGenAboveGeneration => {
                "the state_gen field exceeds the generation field"
            }
            FormatError::NonZeroDesktopBindingId => "the binding_id field must be zero on desktop",
            #[cfg(feature = "mac-signer")]
            FormatError::ZeroMacBindingId => "the Mac binding_id field must be nonzero",
            FormatError::BadSlotCount => "the slot_count field is outside the allowed range",
            FormatError::TruncatedSlot => "a slot record is truncated",
            FormatError::SlotOrder => "the slot_id field is out of order or repeated",
            FormatError::InvalidEncappedKey => "the slot enc field is not a valid curve point",
            FormatError::TruncatedSlotSet => "the sealed slot set is truncated",
            FormatError::BadSlotSetLength => "the slot_set_len field does not match the slot count",
            FormatError::TrailingBytes => "the keyring contains trailing bytes",
            factor => factor.factor_message(),
        })
    }
}

impl FormatError {
    fn factor_message(&self) -> &'static str {
        match self {
            Self::BadFactorCount => "the factor_count field is outside the allowed range",
            Self::TruncatedFactor => "a factor entry is truncated",
            Self::UnknownFactorKind => "the factor kind field is unknown",
            Self::DisallowedFactorForPlatform => {
                "the factor kind field is not allowed on this platform"
            }
            Self::DuplicateFactorKind => "the factor entries repeat a single-use factor kind",
            Self::TooManySecurityKeys => "the factor entries exceed the security key limit",
            Self::FactorOrder => "the factor entries are out of canonical order",
            Self::BadParamsLength => "the params_len field does not match the factor kind",
            Self::UnsupportedPasswordAlgorithm => "the password algorithm field is not supported",
            Self::UnsupportedPasswordParams => {
                "the password cost fields are outside the allowed table"
            }
            Self::InvalidFidoUv => "the security key uv field is invalid",
            Self::InvalidFidoTransports => "the security key transports field is invalid",
            Self::InvalidFidoCredentialKey => {
                "the security key credential_pk field is not a valid curve point"
            }
            Self::BadFidoCredentialIdLength => {
                "the security key credential_id_len field is outside the allowed range"
            }
            Self::InvalidTouchIdKey => "the touch id enclave_pk field is not a valid curve point",
            _ => unreachable!("header and record errors handled by Display"),
        }
    }
}

impl std::error::Error for FormatError {}
