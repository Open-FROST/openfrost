//! This module implements descriptor rescanning, wallet queries, fee estimation, and broadcast.

use ofw_codec::hex;
use ofw_json::{Number, Value};

use crate::parse::{
    decode_non_empty_hex, encode_import_now, parse_fee_estimate, parse_import_results,
    verify_rescan_reply,
};
use crate::parse_tx::{parse_tx_entries, parse_utxos, parse_wallet_tx_raw};
use crate::rpc::{encode_wallet_path, RpcLimits};
use crate::transport::Connector;
use crate::{
    BlockHash, ChainInfo, CoreRpcClient, CoreRpcError, CoreUtxo, FeeEstimate, FeeMode,
    ImportDescriptor, PrunePolicy, ScanStart, Txid, WalletTxEntry, WalletTxRaw,
};

/// Bitcoin Core `estimatesmartfee` accepts confirmation targets from 1 to 1008 blocks.
const MAX_FEE_CONF_TARGET: u16 = 1008;

impl<C: Connector> CoreRpcClient<C> {
    /// `import_descriptors_and_rescan` imports watch-only descriptors with `timestamp: "now"` and
    /// rescans by exact block height.
    ///
    /// Sending `"now"` skips Bitcoin Core's two-hour `TIMESTAMP_WINDOW` subtraction, which would
    /// otherwise undershoot `pruneheight` on pruned nodes.
    ///
    /// # Errors
    ///
    /// Empty descriptor lists, invalid ranges, or invalid wallet names return
    /// [`CoreRpcError::InvalidTarget`]. Pruned nodes past `birthday_height` return
    /// [`CoreRpcError::PrunedBelowBirthday`] under [`PrunePolicy::StrictBirthday`].
    pub fn import_descriptors_and_rescan(
        &mut self,
        wallet: &str,
        descs: &[ImportDescriptor],
        birthday_height: u64,
        policy: PrunePolicy,
        chain: &ChainInfo,
    ) -> Result<ScanStart, CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        if descs.is_empty() {
            return Err(CoreRpcError::InvalidTarget);
        }
        let scan_start = compute_scan_start(birthday_height, policy, chain)?;
        let encoded = descs
            .iter()
            .map(encode_import_now)
            .collect::<Result<Vec<_>, _>>()?;
        let limits = self.limits();
        let reply = self.call(
            &wallet_path,
            "importdescriptors",
            vec![Value::Array(encoded)],
            limits,
        )?;
        check_import_success(&parse_import_results(&reply, descs.len())?)?;
        self.rescan_from_height(&wallet_path, scan_start.start_height)?;
        Ok(scan_start)
    }

    /// `list_transactions` returns up to `count` watch-only wallet transactions after skipping
    /// `skip` entries.
    ///
    /// # Errors
    ///
    /// Invalid wallet names return [`CoreRpcError::InvalidTarget`]. Malformed amounts return
    /// [`CoreRpcError::AmountOverflow`].
    pub fn list_transactions(
        &mut self,
        wallet: &str,
        count: u32,
        skip: u32,
    ) -> Result<Vec<WalletTxEntry>, CoreRpcError> {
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

    /// `list_unspent` lists unspent wallet outputs between `min_conf` and `max_conf`
    /// confirmations.
    ///
    /// # Errors
    ///
    /// `min_conf > max_conf` or invalid wallet names return [`CoreRpcError::InvalidTarget`].
    /// Per-output or cumulative values above [`crate::MAX_MONEY`] return
    /// [`CoreRpcError::AmountOverflow`].
    pub fn list_unspent(
        &mut self,
        wallet: &str,
        min_conf: u32,
        max_conf: u32,
    ) -> Result<Vec<CoreUtxo>, CoreRpcError> {
        if min_conf > max_conf {
            return Err(CoreRpcError::InvalidTarget);
        }
        let wallet_path = encode_wallet_path(wallet)?;
        let params = vec![
            Value::Number(Number::from(u64::from(min_conf))),
            Value::Number(Number::from(u64::from(max_conf))),
        ];
        let limits = self.limits();
        let value = self.call(&wallet_path, "listunspent", params, limits)?;
        parse_utxos(&value)
    }

    /// `get_wallet_transaction` fetches a wallet transaction and its raw bytes from Bitcoin Core's
    /// wallet database, even when the containing block is pruned.
    ///
    /// # Errors
    ///
    /// Invalid wallet names return [`CoreRpcError::InvalidTarget`]. A mismatched `txid` or invalid
    /// transaction hex returns [`CoreRpcError::InvalidResponse`].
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

    /// `send_raw_transaction` broadcasts raw transaction bytes and returns the confirmed `Txid`.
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

    /// This runs `rescanblockchain` from an exact block height and maps pruned-block errors.
    fn rescan_from_height(&mut self, wallet_path: &str, start: u64) -> Result<(), CoreRpcError> {
        let params = vec![Value::Number(Number::from(start))];
        let limits = self.limits().cap(RpcLimits::SMALL);
        let reply = self
            .call(wallet_path, "rescanblockchain", params, limits)
            .map_err(map_pruned_error)?;
        verify_rescan_reply(&reply, start)
    }
}

/// This computes the exact rescan height against `chain.prune_height` under `policy`.
fn compute_scan_start(
    birthday_height: u64,
    policy: PrunePolicy,
    chain: &ChainInfo,
) -> Result<ScanStart, CoreRpcError> {
    if !chain.pruned {
        return Ok(ScanStart {
            start_height: birthday_height,
            clamped_from: None,
        });
    }
    let prune_height = chain.prune_height.ok_or(CoreRpcError::InvalidResponse)?;
    if birthday_height >= prune_height {
        return Ok(ScanStart {
            start_height: birthday_height,
            clamped_from: None,
        });
    }
    match policy {
        PrunePolicy::StrictBirthday => Err(CoreRpcError::PrunedBelowBirthday {
            birthday_height,
            prune_height,
        }),
        PrunePolicy::ClampToPruned => Ok(ScanStart {
            start_height: prune_height,
            clamped_from: Some(birthday_height),
        }),
    }
}

/// This stops before rescanning when any imported descriptor failed in Bitcoin Core.
fn check_import_success(results: &[crate::ImportResult]) -> Result<(), CoreRpcError> {
    for result in results {
        if !result.success {
            return match &result.error {
                Some((code, message)) => Err(CoreRpcError::Rpc {
                    code: *code,
                    message: message.clone(),
                }),
                None => Err(CoreRpcError::InvalidResponse),
            };
        }
    }
    Ok(())
}

/// This maps Bitcoin Core RPC errors mentioning pruned block data to [`CoreRpcError::BlockPruned`].
fn map_pruned_error(error: CoreRpcError) -> CoreRpcError {
    match &error {
        CoreRpcError::Rpc { code, message }
            if matches!(*code, -1 | -5) && message.to_ascii_lowercase().contains("pruned") =>
        {
            CoreRpcError::BlockPruned
        }
        _ => error,
    }
}
