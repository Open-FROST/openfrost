//! This module defines Electrum protocol data types, limits and timeout settings.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use ofw_codec::hex;
use ofw_json::Limits as JsonLimits;

use crate::{ElectrumError, ScriptHash};

/// Bitcoin caps total supply at 21,000,000 BTC, which equals 2,100,000,000,000,000 satoshis.
pub const MAX_MONEY: u64 = 2_100_000_000_000_000;

/// Each JSON-RPC line holds at most 10 MiB by default so 4M WU hex transactions fit with margin.
const DEFAULT_MAX_LINE_BYTES: usize = 10 * 1024 * 1024;

/// A client buffers at most 4,096 server notifications by default.
const DEFAULT_MAX_QUEUED_NOTIFICATIONS: usize = 4_096;

/// One RPC call accepts at most 1,024 interleaved notifications before failing.
const DEFAULT_MAX_NOTIFICATIONS_PER_CALL: usize = 1_024;

/// History and UTXO responses hold at most 32,768 entries by default.
const DEFAULT_MAX_HISTORY_ITEMS: usize = 32_768;

/// The JSON parser allows up to 262,144 values per Electrum message by default.
const DEFAULT_MAX_JSON_VALUES: usize = 262_144;

/// The JSON parser allows nesting up to 32 levels by default.
const DEFAULT_MAX_JSON_DEPTH: usize = 32;

/// The default TCP connect timeout is 10 seconds.
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The default per-call request timeout is 15 seconds.
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// `Txid` holds a 32-byte Bitcoin transaction hash in internal SHA-256d byte order.
///
/// [`Txid::from_hex`] and [`Txid::to_hex`] reverse the bytes to match Electrum and Bitcoin RPC
/// display order. [`Txid::as_bytes`] matches block header Merkle roots and serialized outpoints.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Txid([u8; 32]);

impl Txid {
    /// `from_bytes` wraps 32 bytes in internal Bitcoin SHA-256d byte order.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// `as_bytes` returns the 32 bytes in internal Bitcoin SHA-256d byte order.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// `to_hex` reverses the bytes and encodes 64 lowercase RPC display hex digits.
    pub fn to_hex(&self) -> String {
        let mut display = self.0;
        display.reverse();
        hex::encode(&display)
    }

    /// `from_hex` decodes 64 RPC display hex digits and reverses them into internal byte order.
    ///
    /// # Errors
    ///
    /// Non-hex characters or any length other than 64 hex digits give [`ElectrumError::Protocol`].
    pub fn from_hex(text: &str) -> Result<Self, ElectrumError> {
        let mut bytes = decode_32_hex(text)?;
        bytes.reverse();
        Ok(Self(bytes))
    }
}

impl fmt::Debug for Txid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Txid({})", self.to_hex())
    }
}

impl fmt::Display for Txid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for Txid {
    type Err = ElectrumError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_hex(text)
    }
}

/// `StatusHash` holds a 32-byte Electrum scripthash history digest in wire byte order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatusHash([u8; 32]);

impl StatusHash {
    /// `from_bytes` wraps 32 status digest bytes in Electrum wire order.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// `as_bytes` returns the 32 status digest bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// `to_hex` formats the status digest as 64 lowercase ASCII hex digits.
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }

    /// `from_hex` decodes 64 ASCII hex digits into a [`StatusHash`].
    ///
    /// # Errors
    ///
    /// Non-hex characters or any length other than 64 hex digits give [`ElectrumError::Protocol`].
    pub fn from_hex(text: &str) -> Result<Self, ElectrumError> {
        Ok(Self(decode_32_hex(text)?))
    }
}

impl fmt::Debug for StatusHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StatusHash({})", self.to_hex())
    }
}

impl fmt::Display for StatusHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for StatusHash {
    type Err = ElectrumError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_hex(text)
    }
}

/// `HeaderTip` holds a block height and its raw 80-byte Bitcoin block header.
///
/// Header bytes arrive directly from the Electrum server without Proof-of-Work verification.
/// Callers must check Proof of Work and checkpoint chain linkage before trusting the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderTip {
    /// This is the block height of the header.
    pub height: u64,
    /// This is the raw 80-byte serialized Bitcoin block header.
    pub header: [u8; 80],
}

/// `HeadersChunk` holds a batch of contiguous 80-byte headers from `blockchain.block.headers`.
///
/// Header bytes arrive directly from the Electrum server without Proof-of-Work verification.
/// Callers must verify Proof of Work and parent-hash linkage before using any header for SPV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadersChunk {
    /// This is the number of headers returned in `headers`.
    pub count: u32,
    /// These are the raw 80-byte Bitcoin block headers in ascending height order.
    pub headers: Vec<[u8; 80]>,
    /// This is the server's reported maximum header count per call.
    pub max: u32,
}

/// `HistoryItem` is one transaction entry from `blockchain.scripthash.get_history`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryItem {
    /// This is the transaction hash.
    pub txid: Txid,
    /// Positive values are confirmed block heights. Zero and `-1` denote mempool transactions.
    pub height: i64,
    /// This is the transaction fee in satoshis when the server reports fees for mempool entries.
    pub fee: Option<u64>,
}

/// `ElectrumUtxo` is one unspent output from `blockchain.scripthash.listunspent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectrumUtxo {
    /// This is the funding transaction hash.
    pub txid: Txid,
    /// This is the zero-based output index inside the transaction.
    pub vout: u32,
    /// Positive values are confirmed block heights, and zero marks an unconfirmed output.
    pub height: u64,
    /// This is the output value in satoshis, bounded by [`MAX_MONEY`].
    pub value_sats: u64,
}

/// `ScriptBalance` holds confirmed and unconfirmed balances from `get_balance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptBalance {
    /// This is the confirmed balance in satoshis, bounded by [`MAX_MONEY`].
    pub confirmed_sats: u64,
    /// This is the signed unconfirmed delta in satoshis, bounded by `+/- MAX_MONEY`.
    pub unconfirmed_sats: i64,
}

/// `Notification` is an unsolicited server push for an active Electrum subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    /// The server pushed a new chain tip header.
    Header(HeaderTip),
    /// The server pushed a status update for a subscribed scripthash.
    ScriptHash {
        /// This is the subscribed scripthash whose history changed.
        scripthash: ScriptHash,
        /// This is the updated history digest, or `None` when the history is empty.
        status: Option<StatusHash>,
    },
}

/// `ElectrumLimits` bounds line length, JSON parsing, notification queues and list lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElectrumLimits {
    /// This caps a single incoming newline-delimited JSON line before allocation grows.
    pub max_line_bytes: usize,
    /// This caps queued notifications held inside the client.
    pub max_queued_notifications: usize,
    /// This caps interleaved notifications accepted during one RPC call.
    pub max_notifications_per_call: usize,
    /// This caps entries returned by `get_history` and `list_unspent`.
    pub max_history_items: usize,
    /// These are the byte, value and depth limits passed to `ofw-json`.
    pub json: JsonLimits,
}

impl Default for ElectrumLimits {
    fn default() -> Self {
        Self {
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            max_queued_notifications: DEFAULT_MAX_QUEUED_NOTIFICATIONS,
            max_notifications_per_call: DEFAULT_MAX_NOTIFICATIONS_PER_CALL,
            max_history_items: DEFAULT_MAX_HISTORY_ITEMS,
            json: JsonLimits {
                max_bytes: DEFAULT_MAX_LINE_BYTES,
                max_values: DEFAULT_MAX_JSON_VALUES,
                max_depth: DEFAULT_MAX_JSON_DEPTH,
            },
        }
    }
}

/// `ElectrumTimeouts` sets connection and per-call deadline durations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElectrumTimeouts {
    /// This bounds TCP setup, TLS handshake and pin verification. The default is 10 seconds.
    pub connect: Duration,
    /// This bounds each complete RPC call across reads, writes and flushes. The default is 15 seconds.
    pub request: Duration,
}

impl Default for ElectrumTimeouts {
    fn default() -> Self {
        Self {
            connect: DEFAULT_CONNECT_TIMEOUT,
            request: DEFAULT_REQUEST_TIMEOUT,
        }
    }
}

/// Decodes 64 ASCII hex digits into a fixed 32-byte array without decoding oversized strings.
pub(crate) fn decode_32_hex(text: &str) -> Result<[u8; 32], ElectrumError> {
    if text.len() != 64 {
        return Err(ElectrumError::Protocol);
    }
    let decoded = hex::decode(text).map_err(|_| ElectrumError::Protocol)?;
    decoded.try_into().map_err(|_| ElectrumError::Protocol)
}
