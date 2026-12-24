//! CTAP 2.1's message framing, command codes, RP ids, permissions and response fields.

use core::fmt;
use sha2::{Digest, Sha256};

use crate::cbor::{decode, Map, Value};
use crate::entropy::Draw;
use crate::error::{FidoError, Status};

/// `authenticatorMakeCredential`.
pub(crate) const CMD_MAKE_CREDENTIAL: u8 = 0x01;
/// `authenticatorGetAssertion`.
pub(crate) const CMD_GET_ASSERTION: u8 = 0x02;
/// `authenticatorGetInfo`.
pub(crate) const CMD_GET_INFO: u8 = 0x04;
/// `authenticatorClientPIN`.
pub(crate) const CMD_CLIENT_PIN: u8 = 0x06;

/// The longest response design 24 accepts, CTAPHID's largest message.
pub const MAX_RESPONSE_LEN: usize = 7_609;

/// The request limit for a key whose `getInfo` gives no `maxMsgSize`.
pub const DEFAULT_MAX_MSG_SIZE: usize = 1_024;

/// The text WebAuthn gives every public-key credential descriptor and parameter.
pub(crate) const PUBLIC_KEY: &str = "public-key";

pub(crate) const STATUS_OK: u8 = 0x00;

// The error statuses that design 24's error rules name, from CTAP 2.1 section 8.2.
/// `CTAP2_ERR_NO_CREDENTIALS`.
pub(crate) const ERR_NO_CREDENTIALS: u8 = 0x2E;
/// `CTAP2_ERR_PIN_INVALID`.
pub(crate) const ERR_PIN_INVALID: u8 = 0x31;
/// `CTAP2_ERR_PIN_BLOCKED`.
pub(crate) const ERR_PIN_BLOCKED: u8 = 0x32;
/// `CTAP2_ERR_PIN_AUTH_INVALID`.
pub(crate) const ERR_PIN_AUTH_INVALID: u8 = 0x33;
/// `CTAP2_ERR_PIN_AUTH_BLOCKED`.
pub(crate) const ERR_PIN_AUTH_BLOCKED: u8 = 0x34;
/// `CTAP2_ERR_PIN_POLICY_VIOLATION`.
pub(crate) const ERR_PIN_POLICY_VIOLATION: u8 = 0x37;
/// `CTAP2_ERR_UV_BLOCKED`.
pub(crate) const ERR_UV_BLOCKED: u8 = 0x3C;
/// `CTAP2_ERR_UV_INVALID`.
pub(crate) const ERR_UV_INVALID: u8 = 0x3F;

/// Bytes of a SHA-256 hash, as in an RP id hash or a `clientDataHash`.
pub(crate) const HASH_LEN: usize = 32;

// The registry's `clientDataHash` draw must fill a whole hash.
const _: () = assert!(HASH_LEN == Draw::FidoClientDataHash.byte_len());

/// One request for the caller's transport: a CTAP command byte, then its CBOR parameters.
///
/// A request carries only public data and ciphertext. NFC sends it in `NFCCTAP_MSG`, and USB in
/// `CTAPHID_CBOR`.
#[derive(Clone, PartialEq, Eq)]
pub struct Request(Vec<u8>);

impl Request {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Checks the request against the key's message limit.
    pub(crate) fn within(self, max_msg_size: usize) -> Result<Self, FidoError> {
        if self.0.len() > max_msg_size {
            return Err(FidoError::RequestTooLarge);
        }
        Ok(self)
    }

    /// Returns the bytes to send: the command byte, then the CBOR parameters.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Returns the CTAP command byte.
    pub fn command(&self) -> u8 {
        self.0[0]
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Request(command {:#04x}, {} bytes)",
            self.command(),
            self.0.len()
        )
    }
}

/// The RP id that scopes every credential this crate makes. These ids aren't domains, like
/// OpenSSH's `ssh:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpId {
    /// `openfrost:signer`, for the phone and Mac signers.
    Signer,
    /// `openfrost:wallet`, for the desktop wallet.
    Wallet,
}

impl RpId {
    /// Returns the RP id's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RpId::Signer => "openfrost:signer",
            RpId::Wallet => "openfrost:wallet",
        }
    }

    /// Returns SHA-256 of the RP id, the hash that authenticator data carries.
    pub(crate) fn hash(self) -> [u8; HASH_LEN] {
        Sha256::digest(self.as_str().as_bytes()).into()
    }
}

/// The one permission a token carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// `mc` (0x01), for `authenticatorMakeCredential`.
    MakeCredential,
    /// `ga` (0x02), for `authenticatorGetAssertion`.
    GetAssertion,
}

impl Permission {
    pub(crate) const fn bits(self) -> u64 {
        match self {
            Permission::MakeCredential => 0x01,
            Permission::GetAssertion => 0x02,
        }
    }
}

/// Checks a response's length and status, and decodes its CBOR map.
pub(crate) fn response_map(response: &[u8]) -> Result<Value<'_>, FidoError> {
    if response.len() > MAX_RESPONSE_LEN {
        return Err(FidoError::ResponseTooLong);
    }
    let Some((&status, body)) = response.split_first() else {
        return Err(FidoError::Malformed("status"));
    };
    if status != STATUS_OK {
        return Err(FidoError::Status(Status::from_code(status)));
    }
    let value = decode(body)?;
    if value.as_map().is_none() {
        return Err(FidoError::Malformed("response"));
    }
    Ok(value)
}

/// Returns the map that [`response_map`] checked.
pub(crate) fn top<'v, 'a>(value: &'v Value<'a>) -> Map<'v, 'a> {
    value.as_map().expect("response_map checks for a map")
}

/// Returns the required value under `key`.
pub(crate) fn field<'v, 'a>(
    map: Map<'v, 'a>,
    key: i64,
    name: &'static str,
) -> Result<&'v Value<'a>, FidoError> {
    map.int(key).ok_or(FidoError::Malformed(name))
}

/// Reads a byte string.
pub(crate) fn bytes<'a>(value: &Value<'a>, name: &'static str) -> Result<&'a [u8], FidoError> {
    value.as_bytes().ok_or(FidoError::Malformed(name))
}

/// Reads a byte string of exactly `N` bytes.
pub(crate) fn exact<const N: usize>(
    value: &Value<'_>,
    name: &'static str,
) -> Result<[u8; N], FidoError> {
    bytes(value, name)?
        .try_into()
        .map_err(|_| FidoError::Malformed(name))
}

/// Reads an unsigned integer.
pub(crate) fn uint(value: &Value<'_>, name: &'static str) -> Result<u64, FidoError> {
    value.as_uint().ok_or(FidoError::Malformed(name))
}

/// Reads a map.
pub(crate) fn map<'v, 'a>(
    value: &'v Value<'a>,
    name: &'static str,
) -> Result<Map<'v, 'a>, FidoError> {
    value.as_map().ok_or(FidoError::Malformed(name))
}

/// Reads an array.
pub(crate) fn array<'v, 'a>(
    value: &'v Value<'a>,
    name: &'static str,
) -> Result<&'v [Value<'a>], FidoError> {
    value.as_array().ok_or(FidoError::Malformed(name))
}
