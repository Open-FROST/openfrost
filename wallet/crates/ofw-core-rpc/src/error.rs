//! This module defines network identifiers and errors for Bitcoin Core JSON-RPC calls.

use std::fmt;

use ofw_http::HttpError;
use ofw_json::JsonError;

/// Bitcoin Core error messages truncate at 160 printable ASCII characters.
const MAX_RPC_MESSAGE_LEN: usize = 160;

/// This names the Bitcoin network that a wallet belongs to for life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChainNetwork {
    /// This is Bitcoin mainnet, which Bitcoin Core names `main`.
    Main,
    /// This is Bitcoin testnet3, which Bitcoin Core names `test`.
    Testnet3,
    /// This is Bitcoin testnet4, which Bitcoin Core names `testnet4`.
    Testnet4,
    /// This is Bitcoin signet, which Bitcoin Core names `signet`.
    Signet,
    /// This is a local regression test network, which Bitcoin Core names `regtest`.
    Regtest,
}

impl ChainNetwork {
    /// `core_chain_name` returns the exact `chain` string that Bitcoin Core reports.
    pub const fn core_chain_name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Testnet3 => "test",
            Self::Testnet4 => "testnet4",
            Self::Signet => "signet",
            Self::Regtest => "regtest",
        }
    }
}

impl fmt::Display for ChainNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.core_chain_name())
    }
}

/// This explains why a Bitcoin Core JSON-RPC operation failed.
///
/// No variant stores credentials or request parameters, so formatting an error never leaks a
/// password or a cookie.
#[derive(Debug)]
pub enum CoreRpcError {
    /// The `.cookie` file is missing, unreadable, non-regular, over 512 bytes, or malformed.
    InvalidCookie,
    /// The username or password is empty, contains a forbidden colon, or holds control bytes.
    InvalidAuth,
    /// The host, wallet name, timeout, or call parameter fails validation before a request sends.
    InvalidTarget,
    /// Bitcoin Core refused the credentials with HTTP 401.
    Unauthorized,
    /// The underlying HTTP exchange or socket connection failed.
    Http(HttpError),
    /// Bitcoin Core returned JSON that failed strict parsing or exceeded the configured limits.
    Json(JsonError),
    /// The JSON-RPC reply carried a missing, null, non-integer, or mismatched `id` field.
    IdMismatch,
    /// The JSON-RPC reply broke the protocol shape or returned unexpected field types.
    InvalidResponse,
    /// Bitcoin Core returned a structured JSON-RPC error object.
    Rpc {
        /// This is the numeric error code from Bitcoin Core.
        code: i64,
        /// This is the error text, filtered to at most 160 printable ASCII characters.
        message: String,
    },
    /// Bitcoin Core runs a different network than the wallet requires.
    WrongNetwork {
        /// This is the network the wallet expects.
        expected: ChainNetwork,
        /// This is the sanitized chain name that Bitcoin Core reported.
        actual: String,
    },
    /// The target Bitcoin Core wallet holds private keys or lacks descriptor wallet support.
    NotWatchOnlyDescriptorWallet,
    /// Bitcoin Core pruned blocks past the wallet's birthday height under a strict policy.
    PrunedBelowBirthday {
        /// This is the wallet birthday height requested by the caller.
        birthday_height: u64,
        /// This is the lowest block height still present on the node.
        prune_height: u64,
    },
    /// Bitcoin Core pruned the requested block data.
    BlockPruned,
    /// Bitcoin Core imported at least one descriptor at `"now"`, and another entry failed.
    ///
    /// Callers must check which descriptors exist in Bitcoin Core before retrying the import.
    PartialImport {
        /// This is the count of descriptors that Bitcoin Core accepted before returning.
        imported: usize,
        /// This is the zero-based index of the first descriptor entry that failed.
        failed_index: usize,
        /// This is the underlying RPC or response error for the failed entry.
        cause: Box<CoreRpcError>,
    },
    /// Bitcoin Core imported descriptors at `"now"`, then `rescanblockchain` failed.
    ///
    /// Callers can retry the scan through [`crate::CoreRpcClient::rescan_blockchain`] without
    /// importing the descriptors again.
    RescanFailedAfterImport {
        /// This is the exact block height passed to `rescanblockchain`.
        start_height: u64,
        /// This is the underlying RPC or transport error from `rescanblockchain`.
        cause: Box<CoreRpcError>,
    },
    /// A bitcoin amount or fee rate overflows, goes negative where forbidden, or uses sub-satoshi
    /// digits.
    AmountOverflow,
}

impl CoreRpcError {
    /// `rpc` builds an [`CoreRpcError::Rpc`] after filtering `raw_message` to at most 160
    /// printable ASCII characters.
    pub fn rpc(code: i64, raw_message: &str) -> Self {
        Self::Rpc {
            code,
            message: sanitize_ascii(raw_message, MAX_RPC_MESSAGE_LEN),
        }
    }

    /// This gives the fixed ASD-STE100 message for fieldless error variants.
    fn static_message(&self) -> Option<&'static str> {
        match self {
            Self::InvalidCookie => Some("the Bitcoin Core cookie file isn't valid"),
            Self::InvalidAuth => Some("the Bitcoin Core RPC credentials aren't valid"),
            Self::InvalidTarget => Some("the Bitcoin Core RPC target isn't valid"),
            Self::Unauthorized => Some("Bitcoin Core refused the RPC credentials"),
            Self::IdMismatch => Some("the JSON-RPC response carried the wrong id"),
            Self::InvalidResponse => Some("the Bitcoin Core response isn't valid"),
            Self::NotWatchOnlyDescriptorWallet => {
                Some("the Bitcoin Core wallet isn't a watch-only descriptor wallet")
            }
            Self::BlockPruned => Some("Bitcoin Core pruned the requested block"),
            Self::AmountOverflow => Some("a bitcoin amount or fee rate is out of range"),
            _ => None,
        }
    }
}

/// This keeps printable ASCII characters, collapses whitespace to single spaces, and caps length.
pub(crate) fn sanitize_ascii(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut pending_space = false;
    for byte in raw.bytes() {
        if byte.is_ascii_graphic() {
            if pending_space && !out.is_empty() {
                if out.len() + 1 >= max_len {
                    break;
                }
                out.push(' ');
            }
            pending_space = false;
            if out.len() >= max_len {
                break;
            }
            out.push(char::from(byte));
        } else if byte.is_ascii_whitespace() {
            pending_space = true;
        }
    }
    out
}

impl fmt::Display for CoreRpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(text) = self.static_message() {
            return f.write_str(text);
        }
        match self {
            Self::Http(error) => write!(f, "the HTTP request failed, because {error}"),
            Self::Json(error) => write!(f, "the JSON response failed, because {error}"),
            Self::Rpc { code, message } => fmt_rpc_error(f, *code, message),
            Self::WrongNetwork { expected, actual } => {
                write!(f, "Bitcoin Core runs {actual} instead of {expected}")
            }
            _ => self.fmt_rescan_error(f),
        }
    }
}

impl CoreRpcError {
    /// This formats pruning and descriptor-import error variants.
    fn fmt_rescan_error(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrunedBelowBirthday {
                birthday_height,
                prune_height,
            } => write!(
                f,
                "Bitcoin Core pruned blocks up to {prune_height}, past birthday {birthday_height}"
            ),
            Self::PartialImport {
                imported,
                failed_index,
                ..
            } => write!(
                f,
                "Bitcoin Core imported {imported} descriptors before entry {failed_index} failed"
            ),
            Self::RescanFailedAfterImport { start_height, .. } => write!(
                f,
                "Bitcoin Core imported descriptors, but rescanning from {start_height} failed"
            ),
            _ => unreachable!("Display handles every other variant"),
        }
    }
}

/// This formats a structured Bitcoin Core error with or without a sanitized message.
fn fmt_rpc_error(f: &mut fmt::Formatter<'_>, code: i64, message: &str) -> fmt::Result {
    if message.is_empty() {
        write!(f, "Bitcoin Core returned RPC error {code}")
    } else {
        write!(
            f,
            "Bitcoin Core returned RPC error {code} with text {message}"
        )
    }
}

impl std::error::Error for CoreRpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::PartialImport { cause, .. } | Self::RescanFailedAfterImport { cause, .. } => {
                Some(cause.as_ref())
            }
            _ => None,
        }
    }
}

impl From<HttpError> for CoreRpcError {
    fn from(error: HttpError) -> Self {
        Self::Http(error)
    }
}

impl From<JsonError> for CoreRpcError {
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}
