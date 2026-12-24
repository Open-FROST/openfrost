//! Errors. Each names what failed, never a value it refused.

use core::fmt;

use crate::cbor::CborError;
use crate::ctap::{
    ERR_NO_CREDENTIALS, ERR_PIN_AUTH_BLOCKED, ERR_PIN_AUTH_INVALID, ERR_PIN_BLOCKED,
    ERR_PIN_INVALID, ERR_PIN_POLICY_VIOLATION, ERR_UV_BLOCKED, ERR_UV_INVALID,
};
use crate::info::PinRetries;
use crate::pin::PinError;

/// This enum names a CTAP status that a security key answered instead of success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// `CTAP2_ERR_PIN_INVALID` (0x31): the PIN was wrong, and the key has tries left.
    /// [`KeyslotClient`](crate::KeyslotClient) reports [`FidoError::WrongPin`] instead when it can
    /// read the counter.
    PinInvalid,
    /// `CTAP2_ERR_PIN_BLOCKED` (0x32): no tries are left, and only a reset of the key helps.
    PinBlocked,
    /// `CTAP2_ERR_PIN_AUTH_INVALID` (0x33): the key refused a `pinUvAuthParam` or `saltAuth`.
    PinAuthInvalid,
    /// `CTAP2_ERR_PIN_AUTH_BLOCKED` (0x34): three wrong PINs in a row, until the key loses power.
    PinAuthBlocked,
    /// `CTAP2_ERR_PIN_POLICY_VIOLATION` (0x37). The PIN must satisfy the key's policy.
    PinPolicyViolation,
    /// `CTAP2_ERR_NO_CREDENTIALS` (0x2E): the credential isn't on this key, or it needs UV.
    NoCredentials,
    /// `CTAP2_ERR_UV_BLOCKED` (0x3C): built-in user verification is locked.
    UvBlocked,
    /// `CTAP2_ERR_UV_INVALID` (0x3F): built-in user verification didn't recognize the user.
    UvInvalid,
    /// Any other status, by its code.
    Other(u8),
}

impl Status {
    /// Names a nonzero status byte.
    pub const fn from_code(code: u8) -> Self {
        match code {
            ERR_PIN_INVALID => Status::PinInvalid,
            ERR_PIN_BLOCKED => Status::PinBlocked,
            ERR_PIN_AUTH_INVALID => Status::PinAuthInvalid,
            ERR_PIN_AUTH_BLOCKED => Status::PinAuthBlocked,
            ERR_NO_CREDENTIALS => Status::NoCredentials,
            ERR_PIN_POLICY_VIOLATION => Status::PinPolicyViolation,
            ERR_UV_BLOCKED => Status::UvBlocked,
            ERR_UV_INVALID => Status::UvInvalid,
            other => Status::Other(other),
        }
    }
}

/// This enum names why a security key operation stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FidoError {
    /// The caller's entropy path failed, or gave four out-of-range key scalars in a row.
    Entropy,
    /// The key answered with an error status.
    Status(Status),
    /// The PIN was wrong, and the key then gave its retry counter.
    WrongPin(PinRetries),
    /// Built-in user verification didn't recognize the user.
    FailedUv {
        /// Tries left before the key locks its built-in verification.
        tries: u64,
    },
    /// A response broke CTAP 2.1's canonical CBOR.
    Cbor(CborError),
    /// A response field is missing, or has the wrong type or length.
    Malformed(&'static str),
    /// A response is longer than 7,609 bytes.
    ResponseTooLong,
    /// A request is longer than the key's `maxMsgSize`, or 1,024 bytes when the key gives none.
    RequestTooLarge,
    /// The key doesn't list `FIDO_2_1` in its versions.
    NotFido21,
    /// The key doesn't list PIN/UV auth protocol 2.
    NoProtocolTwo,
    /// The key doesn't list the `hmac-secret` extension.
    NoHmacSecret,
    /// The key doesn't list the `credProtect` extension.
    NoCredProtect,
    /// The key's key-agreement point isn't a valid P-256 point.
    BadKeyAgreement,
    /// The FIDO PIN isn't printable ASCII of 4 to 63 bytes.
    Pin(PinError),
    /// The key requires a PIN change before it can issue a PIN token.
    PinChangeRequired,
    /// The key offers no PIN or built-in path that grants a token for this command.
    NoUvPath,
    /// The key always verifies its user, so it can't serve a factor with UV off.
    AlwaysUv,
    /// The key can't create a credential on any path that design 24 allows.
    CannotEnroll,
    /// The exchange already asked for a token, so a retry needs a new exchange.
    ExchangeUsed,
    /// The command needs a token from the exchange, and the exchange holds none.
    TokenMissing,
    /// The command must run without a token, and the exchange holds a token.
    TokenUnexpected,
    /// The token's path, permission or RP id differs from what the command needs.
    WrongToken,
    /// The transports value sets no known bit, or a bit other than NFC and USB.
    BadTransports,
    /// The credential id is outside 1 to 1,023 bytes or exceeds the key's limit.
    BadCredentialId,
    /// The answer's credential id differs from the requested id.
    CredentialMismatch,
    /// The authenticator data hashes another RP id.
    RpIdMismatch,
    /// The authenticator data doesn't report user presence.
    NoUserPresence,
    /// The authenticator data's UV flag differs from the factor's UV state.
    UvMismatch,
    /// The authenticator data lacks attested credential data, or carries it in an assertion.
    AttestedData,
    /// The authenticator data lacks the extensions it needs.
    NoExtensions,
    /// The credential may be backed up or synced, so the key doesn't hold it alone.
    BackupEligible,
    /// The key didn't confirm `hmac-secret`, or its output isn't 48 bytes.
    HmacSecret,
    /// The key's `credProtect` level differs from the requested level.
    CredProtectMismatch,
    /// The credential key isn't an ES256 key on P-256.
    BadCredentialKey,
    /// The assertion's signature doesn't verify under the credential key.
    BadSignature,
}

impl From<CborError> for FidoError {
    fn from(error: CborError) -> Self {
        FidoError::Cbor(error)
    }
}

impl From<PinError> for FidoError {
    fn from(error: PinError) -> Self {
        FidoError::Pin(error)
    }
}

impl From<ofw_keyslot::EntropyError> for FidoError {
    fn from(_: ofw_keyslot::EntropyError) -> Self {
        FidoError::Entropy
    }
}

impl fmt::Display for FidoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FidoError::Status(status) => write!(f, "the security key answered {status:?}"),
            FidoError::Cbor(error) => write!(f, "the security key's answer is invalid: {error}"),
            FidoError::Malformed(field) => write!(f, "the security key's {field} is invalid"),
            FidoError::Pin(error) => write!(f, "{error}"),
            FidoError::WrongPin(left) => {
                write!(f, "the PIN is wrong; tries left: {}", left.retries)
            }
            FidoError::FailedUv { tries } => {
                write!(
                    f,
                    "the security key didn't recognize you; tries left: {tries}"
                )
            }
            FidoError::Entropy => f.write_str("the entropy source failed"),
            FidoError::ResponseTooLong => f.write_str("the security key's answer is too long"),
            FidoError::RequestTooLarge => {
                f.write_str("the request is larger than the security key accepts")
            }
            FidoError::NotFido21 => f.write_str("the security key doesn't support FIDO 2.1"),
            FidoError::NoProtocolTwo => {
                f.write_str("the security key doesn't support PIN protocol 2")
            }
            FidoError::NoHmacSecret => f.write_str("the security key doesn't support hmac-secret"),
            FidoError::NoCredProtect => f.write_str("the security key doesn't support credProtect"),
            other => f.write_str(message(*other)),
        }
    }
}

fn message(error: FidoError) -> &'static str {
    match error {
        FidoError::BadKeyAgreement => "the security key's key agreement is invalid",
        FidoError::PinChangeRequired => "Change this security key's PIN first",
        FidoError::NoUvPath => "the security key can't verify its user for this command",
        FidoError::AlwaysUv => "the security key always verifies its user",
        FidoError::CannotEnroll => "the security key can't create a credential",
        FidoError::ExchangeUsed => "this exchange already asked for a token",
        FidoError::TokenMissing => "the command needs a token",
        FidoError::TokenUnexpected => "the command must run without a token",
        FidoError::WrongToken => "the token doesn't fit the command",
        FidoError::BadTransports => "the transports value is invalid",
        FidoError::BadCredentialId => "the credential id length is invalid",
        FidoError::CredentialMismatch => "the security key used another credential",
        FidoError::RpIdMismatch => "the security key answered for another RP id",
        FidoError::NoUserPresence => "the security key didn't report user presence",
        FidoError::UvMismatch => "the security key reported another UV state",
        FidoError::AttestedData => "the security key's credential data is invalid",
        FidoError::NoExtensions => "the security key's answer lacks its extensions",
        FidoError::BackupEligible => "the credential can be backed up or synced",
        FidoError::HmacSecret => "the security key's hmac-secret answer is invalid",
        FidoError::CredProtectMismatch => "the security key set another credProtect level",
        FidoError::BadCredentialKey => "the credential key isn't ES256 on P-256",
        FidoError::BadSignature => "the assertion signature is invalid",
        _ => "the security key operation failed",
    }
}

impl std::error::Error for FidoError {}
