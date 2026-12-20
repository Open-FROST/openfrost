//! This module defines wallet transaction, UTXO, and fee estimation types for Bitcoin Core RPC.

use std::fmt;

use crate::{BlockHash, Txid};

/// This classifies one wallet transaction entry reported by Bitcoin Core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TxCategory {
    /// Outgoing side of a wallet transaction, including self-sends and change consolidations.
    Send,
    /// A non-coinbase transaction paid the wallet.
    Receive,
    /// A mature coinbase transaction paid the wallet with more than 100 confirmations.
    Generate,
    /// A confirmed coinbase transaction paid the wallet with 100 or fewer confirmations.
    Immature,
    /// A coinbase transaction came from a block that left the active chain.
    Orphan,
}

impl TxCategory {
    /// `as_core_str` returns the exact category string that Bitcoin Core reports.
    pub const fn as_core_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::Receive => "receive",
            Self::Generate => "generate",
            Self::Immature => "immature",
            Self::Orphan => "orphan",
        }
    }
}

impl fmt::Display for TxCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_core_str())
    }
}

/// This represents one wallet transaction entry returned by `listtransactions` or `listsinceblock`.
///
/// Its [`fmt::Debug`] omits `label` so wallet labels stay out of logs.
#[derive(Clone, PartialEq, Eq)]
pub struct WalletTxEntry {
    /// This is the transaction id.
    pub txid: Txid,
    /// This is Bitcoin Core's transaction category.
    pub category: TxCategory,
    /// This is the associated Bitcoin address when Bitcoin Core reports one.
    pub address: Option<String>,
    /// This is Bitcoin Core's fee-exclusive signed amount in satoshis.
    pub amount_sats: i64,
    /// This is Bitcoin Core's signed wallet-relative fee in satoshis when reported.
    ///
    /// It is negative on ordinary sends and can be positive on mixed-ownership transactions.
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
    /// This is the replacing transaction id set by Bitcoin Core on wallet-initiated fee
    /// replacement.
    ///
    /// Watch-only wallets should also inspect `wallet_conflicts`, `mempool_conflicts`,
    /// `confirmations < 0` and `trusted` to detect external replacements.
    pub replaced_by_txid: Option<Txid>,
    /// These are deduplicated conflicting transaction ids from Bitcoin Core's `walletconflicts`.
    pub wallet_conflicts: Vec<Txid>,
    /// These are deduplicated mempool conflict ids from Bitcoin Core's `mempoolconflicts`.
    pub mempool_conflicts: Vec<Txid>,
    /// This is Bitcoin Core's optional `trusted` flag for unconfirmed wallet transactions.
    pub trusted: Option<bool>,
    /// This is Bitcoin Core's optional `abandoned` flag.
    ///
    /// Bitcoin Core 26.0 and newer report this field on all categories, while 24.0 and 25.0
    /// report this field only on `send` entries.
    pub abandoned: Option<bool>,
}

impl fmt::Debug for WalletTxEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WalletTxEntry")
            .field("txid", &self.txid)
            .field("category", &self.category)
            .field("address", &self.address)
            .field("amount_sats", &self.amount_sats)
            .field("fee_sats", &self.fee_sats)
            .field("vout", &self.vout)
            .field("confirmations", &self.confirmations)
            .field("block_hash", &self.block_hash)
            .field("block_height", &self.block_height)
            .field("time", &self.time)
            .field("replaced_by_txid", &self.replaced_by_txid)
            .field("wallet_conflicts", &self.wallet_conflicts)
            .field("mempool_conflicts", &self.mempool_conflicts)
            .field("trusted", &self.trusted)
            .field("abandoned", &self.abandoned)
            .finish_non_exhaustive()
    }
}

/// This holds the parsed result of Bitcoin Core's `listsinceblock` RPC.
///
/// Its [`fmt::Debug`] uses [`WalletTxEntry`]'s redacted formatting so labels stay out of logs.
#[derive(Clone, PartialEq, Eq)]
pub struct SinceBlock {
    /// These are wallet transaction entries since the requested block hash.
    pub transactions: Vec<WalletTxEntry>,
    /// With `include_removed`, Bitcoin Core lists wallet entries from detached blocks.
    /// An entry can have positive confirmations if the active chain includes the transaction again.
    pub removed: Vec<WalletTxEntry>,
    /// Bitcoin Core returns the hash of the block `target_confirmations - 1` blocks back from the tip.
    /// A target of one selects the tip. A target of two selects its parent.
    /// If the target exceeds the chain length, Bitcoin Core returns the genesis hash.
    pub last_block: BlockHash,
}

impl fmt::Debug for SinceBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SinceBlock")
            .field("transactions", &self.transactions)
            .field("removed", &self.removed)
            .field("last_block", &self.last_block)
            .finish_non_exhaustive()
    }
}

/// This holds raw wallet transaction bytes and metadata returned by `gettransaction`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletTxRaw {
    /// This is the transaction id string reported by Bitcoin Core. Callers must parse `raw_tx`
    /// and check that `tx.compute_txid()` matches this id.
    pub txid: Txid,
    /// This is Bitcoin Core's fee-exclusive signed amount in satoshis.
    ///
    /// Call [`Self::wallet_delta_sats`] to include Core's signed wallet-relative fee.
    pub amount_sats: i64,
    /// This is Bitcoin Core's signed wallet-relative fee in satoshis when reported.
    ///
    /// It is negative on ordinary sends and can be positive on mixed-ownership transactions.
    pub fee_sats: Option<i64>,
    /// This is the signed confirmation count. Negative counts mark conflicted transactions.
    pub confirmations: i64,
    /// This is the containing block hash when confirmed.
    pub block_hash: Option<BlockHash>,
    /// This is the containing block height when confirmed.
    pub block_height: Option<u64>,
    /// These are the raw serialized transaction bytes from Bitcoin Core's wallet database.
    pub raw_tx: Vec<u8>,
    /// This is the replacing transaction id set by Bitcoin Core on wallet-initiated fee
    /// replacement.
    ///
    /// Watch-only wallets should also inspect `wallet_conflicts`, `mempool_conflicts`,
    /// `confirmations < 0` and `trusted` to detect external replacements.
    pub replaced_by_txid: Option<Txid>,
    /// These are deduplicated conflicting transaction ids from Bitcoin Core's `walletconflicts`.
    pub wallet_conflicts: Vec<Txid>,
    /// These are deduplicated mempool conflict ids from Bitcoin Core's `mempoolconflicts`.
    pub mempool_conflicts: Vec<Txid>,
    /// This is Bitcoin Core's optional `trusted` flag for unconfirmed wallet transactions.
    pub trusted: Option<bool>,
    /// This is Bitcoin Core's optional `abandoned` flag from `details` entries.
    ///
    /// Bitcoin Core omits change-only outputs from `gettransaction` `details`, so this field stays
    /// `None` on abandoned change-only consolidations. Use `list_since_block` with
    /// `include_change: true` to observe abandonment on those transactions.
    pub abandoned: Option<bool>,
}

impl WalletTxRaw {
    /// `wallet_delta_sats` adds `amount_sats` and `fee_sats` with checked arithmetic.
    ///
    /// This method returns `None` if adding both signed amounts overflows `i64`.
    pub fn wallet_delta_sats(&self) -> Option<i64> {
        self.amount_sats.checked_add(self.fee_sats.unwrap_or(0))
    }
}

/// This represents one unspent output returned by `listunspent`.
///
/// Its [`fmt::Debug`] omits `desc` so wallet descriptors stay out of logs.
#[derive(Clone, PartialEq, Eq)]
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
    /// This is Bitcoin Core's deprecated `spendable` flag.
    ///
    /// Modern Bitcoin Core returns `true` for watch-only descriptor wallets, so this field does
    /// not indicate that Bitcoin Core holds private keys.
    pub spendable: bool,
    /// This is `true` when Bitcoin Core knows how to build a witness for this output.
    pub solvable: bool,
    /// This is `true` when Bitcoin Core considers this output safe to spend.
    pub safe: bool,
    /// This is the descriptor string when Bitcoin Core includes one.
    pub desc: Option<String>,
}

impl fmt::Debug for CoreUtxo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreUtxo")
            .field("txid", &self.txid)
            .field("vout", &self.vout)
            .field("address", &self.address)
            .field("script_pubkey", &self.script_pubkey)
            .field("amount_sats", &self.amount_sats)
            .field("confirmations", &self.confirmations)
            .field("spendable", &self.spendable)
            .field("solvable", &self.solvable)
            .field("safe", &self.safe)
            .finish_non_exhaustive()
    }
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
