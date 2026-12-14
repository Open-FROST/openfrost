//! This module defines [`ElectrumError`] and sanitizes server and transport error text.

use std::fmt;
use std::io;

use ofw_json::JsonError;
use ofw_tls::TlsError;

/// SecureTransport `errSSLNetworkTimeout` status code from `<Security/SecBase.h>`.
const ERR_SSL_NETWORK_TIMEOUT: i32 = -9853;

/// A server JSON-RPC error message keeps at most 160 visible ASCII characters.
const MAX_RPC_MESSAGE_BYTES: usize = 160;

/// This is why an Electrum connection, call or proof check failed.
///
/// Transport errors in [`ElectrumError::Io`] keep only the OS error code or [`io::ErrorKind`],
/// dropping custom payloads. Server messages in [`ElectrumError::Rpc`] keep at most 160 visible
/// ASCII bytes.
#[derive(Debug)]
pub enum ElectrumError {
    /// The TLS handshake, certificate check or pin check failed.
    Tls(TlsError),
    /// The underlying stream failed. Only the OS error code or kind survives.
    Io(io::Error),
    /// The call did not finish before its deadline elapsed.
    TimedOut,
    /// The connection is closed or the peer ended the stream.
    Closed,
    /// A response line grew past the configured byte limit.
    FrameTooLarge,
    /// A response line failed strict JSON parsing.
    Json(JsonError),
    /// The server sent a JSON batch array instead of one object.
    UnexpectedBatch,
    /// A response arrived with a missing, malformed or mismatched request ID.
    IdMismatch,
    /// The server sent more notifications than the call or queue limit permits.
    TooManyNotifications,
    /// The server sent a notification for an unsubscribed channel or scripthash.
    UnsolicitedSubscription,
    /// The server broke the Electrum v1.4 JSON-RPC wire contract.
    Protocol,
    /// The server returned a JSON-RPC error object for the call.
    Rpc {
        /// This is the JSON-RPC integer error code.
        code: i64,
        /// This is the sanitized server error text, capped at 160 ASCII bytes.
        message: String,
    },
    /// The server rejected the broadcast transaction or returned an unexpected txid.
    BroadcastRejected,
    /// A Merkle inclusion proof failed position, duplicate-hash or root verification.
    InvalidMerkleProof,
    /// A satoshi amount, balance or fee rate overflowed or broke fixed-point bounds.
    AmountOverflow,
}

impl ElectrumError {
    /// `rpc` builds a sanitized [`ElectrumError::Rpc`] from a server code and message.
    pub fn rpc(code: i64, raw_message: &str) -> Self {
        Self::Rpc {
            code,
            message: sanitize_rpc_message(raw_message),
        }
    }

    /// `from_io` converts an I/O error into [`Self::TimedOut`] or sanitized [`Self::Io`].
    pub(crate) fn from_io(error: io::Error) -> Self {
        if matches!(
            error.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            return Self::TimedOut;
        }
        Self::Io(sanitize_io(error))
    }
}

impl fmt::Display for ElectrumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tls(error) => write!(f, "the TLS layer failed, because {error}"),
            Self::Io(error) => write!(f, "the transport failed, because {error}"),
            Self::TimedOut => f.write_str("the Electrum call timed out"),
            Self::Closed => f.write_str("the Electrum connection is closed"),
            Self::FrameTooLarge => f.write_str("the server sent a line over the byte limit"),
            Self::Json(error) => write!(f, "the server sent invalid JSON, because {error}"),
            Self::UnexpectedBatch => f.write_str("the server sent a JSON batch array"),
            Self::IdMismatch => f.write_str("the server sent a mismatched response ID"),
            Self::TooManyNotifications => f.write_str("the server exceeded the notification limit"),
            Self::UnsolicitedSubscription => {
                f.write_str("the server sent an unsubscribed notification")
            }
            Self::Protocol => f.write_str("the server broke the Electrum protocol"),
            Self::Rpc { code, message } => {
                write!(f, "the Electrum server returned error {code}, {message}")
            }
            Self::BroadcastRejected => f.write_str("the Electrum server rejected the transaction"),
            Self::InvalidMerkleProof => f.write_str("the Merkle inclusion proof is invalid"),
            Self::AmountOverflow => f.write_str("an Electrum amount or fee rate is out of range"),
        }
    }
}

impl std::error::Error for ElectrumError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tls(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<TlsError> for ElectrumError {
    fn from(error: TlsError) -> Self {
        match &error {
            TlsError::Io(io_err)
                if matches!(
                    io_err.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Self::TimedOut
            }
            TlsError::Handshake {
                status: ERR_SSL_NETWORK_TIMEOUT,
            } => Self::TimedOut,
            _ => Self::Tls(error),
        }
    }
}

impl From<JsonError> for ElectrumError {
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

impl From<io::Error> for ElectrumError {
    /// This maps timeouts to [`ElectrumError::TimedOut`] and strips custom payloads from I/O errors.
    fn from(error: io::Error) -> Self {
        Self::from_io(error)
    }
}

/// Drops custom payloads so transport errors never carry buffer or stream text.
pub(crate) fn sanitize_io(error: io::Error) -> io::Error {
    let sanitized = match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::from(error.kind()),
    };
    drop(error);
    sanitized
}

/// Keeps at most 160 printable ASCII characters from an untrusted server error string.
pub(crate) fn sanitize_rpc_message(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        if out.len() >= MAX_RPC_MESSAGE_BYTES {
            break;
        }
        let clean = if matches!(byte, 0x20..=0x7e) {
            char::from(byte)
        } else {
            '?'
        };
        out.push(clean);
    }
    out
}
