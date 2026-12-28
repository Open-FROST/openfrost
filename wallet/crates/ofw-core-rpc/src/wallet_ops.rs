//! This module implements wallet transaction queries, UTXO lists, fee estimation, and broadcast.

use ofw_codec::hex;
use ofw_json::{Number, Value};

use crate::parse::{decode_non_empty_hex, parse_fee_estimate, req_str};
use crate::parse_tx::{parse_tx_entries, parse_utxos, parse_wallet_tx_raw};
use crate::rescan::map_pruned_error;
use crate::rpc::{encode_wallet_path, RpcLimits};
use crate::transport::Connector;
use crate::{
    BlockHash, CoreRpcClient, CoreRpcError, CoreUtxo, FeeEstimate, FeeMode, SinceBlock, Txid,
    WalletTxEntry, WalletTxRaw,
};

/// Bitcoin Core `estimatesmartfee` accepts confirmation targets from 1 to 1008 blocks.
const MAX_FEE_CONF_TARGET: u16 = 1008;

impl<C: Connector> CoreRpcClient<C> {
    /// `list_transactions` returns up to `count` watch-only wallet transactions after skipping
    /// `skip` entries.
    ///
    /// # Errors
    ///
    /// Invalid wallet names or `count + skip > i32::MAX` return [`CoreRpcError::InvalidTarget`].
    /// Malformed amounts return [`CoreRpcError::AmountOverflow`].
    pub fn list_transactions(
        &mut self,
        wallet: &str,
        count: u32,
        skip: u32,
    ) -> Result<Vec<WalletTxEntry>, CoreRpcError> {
        if u64::from(count) + u64::from(skip) > i32::MAX as u64 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let wallet_path = encode_wallet_path(wallet)?;
        let params = vec![
            Value::String("*".into()),
            Value::Number(Number::from(u64::from(count))),
            Value::Number(Number::from(u64::from(skip))),
            Value::Bool(true),
        ];
        let limits = self.limits();
        let value = self.call(&wallet_path, "listtransactions", params, limits)?;
        parse_tx_entries(&value)
    }

    /// `list_since_block` returns watch-only wallet transactions since `block_hash`, or all wallet
    /// transactions when `block_hash` is `None`.
    ///
    /// Bitcoin Core uses the common ancestor if the requested block left the active chain.
    /// `target_confirmations` selects [the next cursor](SinceBlock::last_block).
    /// It does not filter transactions.
    ///
    /// Pass `include_change: true` to include internal change outputs in both result arrays.
    /// Bitcoin Core reports paired `send` and `receive` entries for self-send consolidations.
    ///
    /// # Errors
    ///
    /// Invalid wallet names or `target_confirmations` outside `1..=i32::MAX` return
    /// [`CoreRpcError::InvalidTarget`]. Malformed replies return [`CoreRpcError::InvalidResponse`].
    /// Malformed amounts return [`CoreRpcError::AmountOverflow`].
    pub fn list_since_block(
        &mut self,
        wallet: &str,
        block_hash: Option<BlockHash>,
        target_confirmations: u32,
        include_removed: bool,
        include_change: bool,
    ) -> Result<SinceBlock, CoreRpcError> {
        if target_confirmations == 0 || target_confirmations > i32::MAX as u32 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let wallet_path = encode_wallet_path(wallet)?;
        let hash_arg = block_hash.map_or(Value::Null, |hash| Value::String(hash.to_hex()));
        let params = vec![
            hash_arg,
            Value::Number(Number::from(u64::from(target_confirmations))),
            Value::Bool(true),
            Value::Bool(include_removed),
            Value::Bool(include_change),
        ];
        let limits = self.history_limits();
        let value = self.call(&wallet_path, "listsinceblock", params, limits)?;
        parse_since_block(&value, include_removed)
    }

    /// `list_unspent` lists unspent wallet outputs between `min_conf` and `max_conf`
    /// confirmations.
    ///
    /// # Errors
    ///
    /// `min_conf > max_conf`, `max_conf > i32::MAX`, or invalid wallet names return
    /// [`CoreRpcError::InvalidTarget`]. Duplicate outpoints or out-of-range confirmation counts
    /// return [`CoreRpcError::InvalidResponse`]. Per-output or cumulative values above
    /// [`crate::MAX_MONEY`] return [`CoreRpcError::AmountOverflow`].
    pub fn list_unspent(
        &mut self,
        wallet: &str,
        min_conf: u32,
        max_conf: u32,
    ) -> Result<Vec<CoreUtxo>, CoreRpcError> {
        if min_conf > max_conf || max_conf > i32::MAX as u32 {
            return Err(CoreRpcError::InvalidTarget);
        }
        let wallet_path = encode_wallet_path(wallet)?;
        let params = vec![
            Value::Number(Number::from(u64::from(min_conf))),
            Value::Number(Number::from(u64::from(max_conf))),
        ];
        let limits = self.history_limits();
        let value = self.call(&wallet_path, "listunspent", params, limits)?;
        parse_utxos(&value, min_conf, max_conf)
    }

    /// `get_wallet_transaction` fetches raw wallet transaction bytes from Bitcoin Core's wallet
    /// database, even when the containing block is pruned.
    ///
    /// This method checks only the JSON `txid` string and never hashes `raw_tx`. Callers must
    /// parse `raw_tx` and verify that `tx.compute_txid()` equals `txid`.
    ///
    /// # Errors
    ///
    /// Invalid wallet names return [`CoreRpcError::InvalidTarget`]. A mismatched `txid`, invalid
    /// transaction hex, or contradictory confirmation fields return
    /// [`CoreRpcError::InvalidResponse`].
    pub fn get_wallet_transaction(
        &mut self,
        wallet: &str,
        txid: Txid,
    ) -> Result<WalletTxRaw, CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        let params = vec![Value::String(txid.to_hex()), Value::Bool(true)];
        let limits = self.limits();
        let value = self.call(&wallet_path, "gettransaction", params, limits)?;
        parse_wallet_tx_raw(&value, txid)
    }

    /// `get_raw_transaction` fetches raw serialized transaction bytes via `getrawtransaction`.
    ///
    /// This method never hashes the returned bytes. Callers must parse the transaction and verify
    /// that `tx.compute_txid()` equals `txid`.
    ///
    /// # Errors
    ///
    /// Pruned block errors from Bitcoin Core map to [`CoreRpcError::BlockPruned`].
    pub fn get_raw_transaction(
        &mut self,
        txid: Txid,
        block_hash: Option<BlockHash>,
    ) -> Result<Vec<u8>, CoreRpcError> {
        let mut params = vec![Value::String(txid.to_hex()), Value::Bool(false)];
        if let Some(hash) = block_hash {
            params.push(Value::String(hash.to_hex()));
        }
        let limits = self.limits();
        let value = self
            .call("/", "getrawtransaction", params, limits)
            .map_err(map_pruned_error)?;
        let Value::String(raw_hex) = value else {
            return Err(CoreRpcError::InvalidResponse);
        };
        decode_non_empty_hex(&raw_hex)
    }

    /// `estimate_smart_fee` asks Bitcoin Core for a fee rate in satoshis per kilovbyte.
    ///
    /// # Errors
    ///
    /// Confirmation targets outside `1..=1008` return [`CoreRpcError::InvalidTarget`]. Zero,
    /// negative, or sub-satoshi rates return [`CoreRpcError::AmountOverflow`].
    pub fn estimate_smart_fee(
        &mut self,
        conf_target: u16,
        mode: FeeMode,
    ) -> Result<FeeEstimate, CoreRpcError> {
        if conf_target == 0 || conf_target > MAX_FEE_CONF_TARGET {
            return Err(CoreRpcError::InvalidTarget);
        }
        let params = vec![
            Value::Number(Number::from(u64::from(conf_target))),
            Value::String(mode.as_core_str().into()),
        ];
        let limits = self.limits().cap(RpcLimits::SMALL);
        let value = self.call("/", "estimatesmartfee", params, limits)?;
        parse_fee_estimate(&value)
    }

    /// `send_raw_transaction` broadcasts raw transaction bytes and returns the `Txid` string that
    /// Bitcoin Core reports.
    ///
    /// This method never hashes `raw_tx`. Callers must verify that the returned `Txid` matches
    /// `tx.compute_txid()`.
    ///
    /// # Errors
    ///
    /// Empty transaction bytes return [`CoreRpcError::InvalidTarget`].
    pub fn send_raw_transaction(&mut self, raw_tx: &[u8]) -> Result<Txid, CoreRpcError> {
        if raw_tx.is_empty() {
            return Err(CoreRpcError::InvalidTarget);
        }
        let params = vec![Value::String(hex::encode(raw_tx))];
        let limits = self.limits().cap(RpcLimits::SMALL);
        let value = self.call("/", "sendrawtransaction", params, limits)?;
        let Value::String(txid_hex) = value else {
            return Err(CoreRpcError::InvalidResponse);
        };
        Txid::from_hex(&txid_hex)
    }
}

/// This parses a `listsinceblock` object strictly using the `listtransactions` entry parser.
fn parse_since_block(value: &Value, include_removed: bool) -> Result<SinceBlock, CoreRpcError> {
    let txs_val = value
        .get("transactions")
        .ok_or(CoreRpcError::InvalidResponse)?;
    let transactions = parse_tx_entries(txs_val)?;
    let removed = if include_removed {
        let rem_val = value.get("removed").ok_or(CoreRpcError::InvalidResponse)?;
        parse_tx_entries(rem_val)?
    } else {
        match value.get("removed") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) if items.is_empty() => Vec::new(),
            _ => return Err(CoreRpcError::InvalidResponse),
        }
    };
    let last_block = BlockHash::from_hex(req_str(value, "lastblock")?)?;
    Ok(SinceBlock {
        transactions,
        removed,
        last_block,
    })
}
