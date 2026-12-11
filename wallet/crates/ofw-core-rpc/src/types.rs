//! This module defines typed Bitcoin Core RPC requests and responses.

use std::fmt;

use ofw_codec::hex;

use crate::{ChainNetwork, CoreRpcError};

/// A Bitcoin transaction id or block hash is 32 bytes, or 64 hex digits.
const HASH_BYTES: usize = 32;
const HASH_HEX_LEN: usize = HASH_BYTES * 2;

/// This defines a 32-byte reversed-hex Bitcoin hash wrapper.
macro_rules! define_hash32 {
    ($name:ident, $doc:expr) => {
        #[doc = $doc]
        ///
        /// The 32 bytes stay in Bitcoin's internal wire order, which is the reverse of RPC hex.
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name([u8; HASH_BYTES]);

        impl $name {
            /// `from_hex` decodes 64 RPC hex digits into internal wire byte order.
            ///
            /// # Errors
            ///
            /// Text that isn't 64 valid hex digits returns [`CoreRpcError::InvalidResponse`].
            pub fn from_hex(text: &str) -> Result<Self, CoreRpcError> {
                decode_reversed_hash(text).map(Self)
            }

            /// `to_hex` formats the hash as 64 lowercase RPC hex digits.
            pub fn to_hex(&self) -> String {
                encode_reversed_hash(&self.0)
            }

            /// `from_internal_bytes` wraps 32 bytes already in Bitcoin internal wire order.
            pub const fn from_internal_bytes(bytes: [u8; HASH_BYTES]) -> Self {
                Self(bytes)
            }

            /// `as_internal_bytes` lends the 32 bytes in Bitcoin internal wire order.
            pub const fn as_internal_bytes(&self) -> &[u8; HASH_BYTES] {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.to_hex())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.to_hex())
            }
        }
    };
}

define_hash32!(Txid, "This is a 32-byte Bitcoin transaction id.");
define_hash32!(BlockHash, "This is a 32-byte Bitcoin block hash.");

/// This holds the verified chain state returned by `getblockchaininfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainInfo {
    /// This is the verified network that Bitcoin Core runs.
    pub chain: ChainNetwork,
    /// This is the height of the best validated block.
    pub blocks: u64,
    /// This is the height of the best validated header.
    pub headers: u64,
    /// This is the hash of the current tip block.
    pub best_block_hash: BlockHash,
    /// This is `true` while Bitcoin Core still runs initial block download.
    pub initial_block_download: bool,
    /// This is `true` when Bitcoin Core prunes old blocks.
    pub pruned: bool,
    /// This is the lowest block height kept on disk when `pruned` is `true`.
    pub prune_height: Option<u64>,
}

/// This chooses how wallet rescanning behaves when a node pruned past the wallet birthday.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrunePolicy {
    /// Refuse the rescan when `prune_height` is higher than the requested birthday height.
    StrictBirthday,
    /// Clamp the rescan start height up to `prune_height`.
    ClampToPruned,
}

/// This reports the exact block heights where Bitcoin Core started and stopped a rescan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanStart {
    /// This is the block height passed to `rescanblockchain`.
    pub start_height: u64,
    /// This is the final block height scanned by `rescanblockchain`, at least `chain.blocks`.
    pub stop_height: u64,
    /// This holds the requested birthday height when a pruned node forced clamping.
    pub clamped_from: Option<u64>,
}

/// This represents the `timestamp` field for an `importdescriptors` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportTimestamp {
    /// Skip automatic timestamp rescanning during `importdescriptors`.
    Now,
    /// Pass a Unix timestamp in seconds.
    Unix(u64),
}

/// This describes one watch-only output descriptor to import into Bitcoin Core.
///
/// Its [`fmt::Debug`] omits the descriptor text to avoid logging wallet keys.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportDescriptor {
    /// This is the checksummed watch-only descriptor string.
    pub desc: String,
    /// This marks the descriptor as active for address generation.
    pub active: bool,
    /// This marks change descriptors when `Some(true)` and receive descriptors when `Some(false)`.
    pub internal: Option<bool>,
    /// This bounds derivation indexes for ranged descriptors as `(start, end)`.
    pub range: Option<(u32, u32)>,
    /// This sets the next derivation index when present.
    pub next_index: Option<u32>,
    /// This records the descriptor timestamp. Rescanning imports override this field to `"now"`.
    pub timestamp: ImportTimestamp,
    /// This attaches an optional label on non-ranged descriptors.
    pub label: Option<String>,
}

impl fmt::Debug for ImportDescriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportDescriptor")
            .field("active", &self.active)
            .field("internal", &self.internal)
            .field("range", &self.range)
            .field("next_index", &self.next_index)
            .field("timestamp", &self.timestamp)
            .finish_non_exhaustive()
    }
}

/// This reports Bitcoin Core's per-descriptor outcome from `importdescriptors`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportResult {
    /// This is `true` when Bitcoin Core accepted the descriptor.
    pub success: bool,
    /// These are sanitized warning messages from Bitcoin Core.
    pub warnings: Vec<String>,
    /// This holds the RPC error code and sanitized text when the import failed.
    pub error: Option<(i64, String)>,
}

/// This represents one wallet transaction entry returned by `listtransactions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletTxEntry {
    /// This is the transaction id.
    pub txid: Txid,
    /// This is Bitcoin Core's category, such as `receive` or `send`.
    pub category: String,
    /// This is the associated Bitcoin address when Bitcoin Core reports one.
    pub address: Option<String>,
    /// This is the signed transaction amount in satoshis.
    pub amount_sats: i64,
    /// This is the signed fee in satoshis when Bitcoin Core reports one.
    pub fee_sats: Option<i64>,
    /// This is the output index when present.
    pub vout: Option<u32>,
    /// This is the signed confirmation count. Negative counts mark conflicted transactions.
    pub confirmations: i64,
    /// This is the containing block hash when confirmed.
    pub block_hash: Option<BlockHash>,
    /// This is the containing block height when confirmed.
    pub block_height: Option<u64>,
    /// This is the Unix timestamp in seconds recorded by Bitcoin Core.
    pub time: u64,
    /// This is the optional wallet label.
    pub label: Option<String>,
}

/// This holds raw wallet transaction bytes and metadata returned by `gettransaction`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletTxRaw {
    /// This is the transaction id string reported by Bitcoin Core. Callers must parse `raw_tx`
    /// and check that `tx.compute_txid()` matches this id.
    pub txid: Txid,
    /// This is the signed wallet delta in satoshis.
    pub amount_sats: i64,
    /// This is the signed fee in satoshis when Bitcoin Core reports one.
    pub fee_sats: Option<i64>,
    /// This is the signed confirmation count. Negative counts mark conflicted transactions.
    pub confirmations: i64,
    /// This is the containing block hash when confirmed.
    pub block_hash: Option<BlockHash>,
    /// This is the containing block height when confirmed.
    pub block_height: Option<u64>,
    /// These are the raw serialized transaction bytes from Bitcoin Core's wallet database.
    pub raw_tx: Vec<u8>,
}

/// This represents one unspent output returned by `listunspent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreUtxo {
    /// This is the funding transaction id.
    pub txid: Txid,
    /// This is the output index.
    pub vout: u32,
    /// This is the Bitcoin address when Bitcoin Core reports one.
    pub address: Option<String>,
    /// These are the decoded `scriptPubKey` bytes.
    pub script_pubkey: Vec<u8>,
    /// This is the output value in satoshis.
    pub amount_sats: u64,
    /// This is the non-negative confirmation count.
    pub confirmations: u64,
    /// This is `true` when Bitcoin Core holds the signing keys for this output.
    pub spendable: bool,
    /// This is `true` when Bitcoin Core knows how to build a witness for this output.
    pub solvable: bool,
    /// This is `true` when Bitcoin Core considers this output safe to spend.
    pub safe: bool,
    /// This is the descriptor string when Bitcoin Core includes one.
    pub desc: Option<String>,
}

/// This selects the fee estimation mode for `estimatesmartfee`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeeMode {
    /// Ask Bitcoin Core for a conservative estimate.
    Conservative,
    /// Ask Bitcoin Core for an economical estimate.
    Economical,
}

impl FeeMode {
    /// `as_core_str` returns the exact mode string expected by Bitcoin Core.
    pub const fn as_core_str(self) -> &'static str {
        match self {
            Self::Conservative => "CONSERVATIVE",
            Self::Economical => "ECONOMICAL",
        }
    }
}

/// This holds the parsed result of `estimatesmartfee`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeeEstimate {
    /// Bitcoin Core returned a positive fee rate and confirmation target.
    Rate {
        /// This is the fee rate in satoshis per 1000 virtual bytes.
        sat_per_kvb: u64,
        /// This is the block count where Bitcoin Core found the estimate.
        blocks: u64,
    },
    /// Bitcoin Core lacked enough mempool history for an estimate.
    Unavailable,
}

/// This decodes 64 hex digits and reverses the 32 bytes into internal Bitcoin wire order.
fn decode_reversed_hash(text: &str) -> Result<[u8; HASH_BYTES], CoreRpcError> {
    if text.len() != HASH_HEX_LEN {
        return Err(CoreRpcError::InvalidResponse);
    }
    let mut decoded = hex::decode(text).map_err(|_| CoreRpcError::InvalidResponse)?;
    decoded.reverse();
    decoded
        .try_into()
        .map_err(|_| CoreRpcError::InvalidResponse)
}

/// This reverses 32 internal bytes into RPC display order and encodes lowercase hex.
fn encode_reversed_hash(bytes: &[u8; HASH_BYTES]) -> String {
    let mut reversed = *bytes;
    reversed.reverse();
    hex::encode(&reversed)
}
