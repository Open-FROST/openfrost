//! This module parses wallet transaction and UTXO lists from Bitcoin Core JSON-RPC replies.

use ofw_codec::hex;
use ofw_json::Value;

use crate::amount::{parse_sats_u64, MAX_MONEY};
use crate::parse::{
    decode_non_empty_hex, opt_sats_i64, opt_string, opt_u64, req_bool, req_i64, req_sats_i64,
    req_str, req_u64,
};
use crate::{BlockHash, CoreRpcError, CoreUtxo, Txid, WalletTxEntry, WalletTxRaw};

/// This parses `listtransactions` entries, preserving negative confirmation counts.
pub(crate) fn parse_tx_entries(value: &Value) -> Result<Vec<WalletTxEntry>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    items.iter().map(parse_one_tx_entry).collect()
}

/// This parses one entry from `listtransactions`.
fn parse_one_tx_entry(item: &Value) -> Result<WalletTxEntry, CoreRpcError> {
    let category = req_str(item, "category")?;
    if category.is_empty() {
        return Err(CoreRpcError::InvalidResponse);
    }
    let confirmations = req_i64(item, "confirmations")?;
    let fee_sats = opt_sats_i64(item, "fee")?;
    let block_hash = opt_block_hash(item, "blockhash")?;
    let block_height = opt_u64(item, "blockheight")?;
    verify_tx_invariants(confirmations, block_hash, block_height, fee_sats)?;
    Ok(WalletTxEntry {
        txid: Txid::from_hex(req_str(item, "txid")?)?,
        category: category.to_owned(),
        address: opt_string(item, "address")?,
        amount_sats: req_sats_i64(item, "amount")?,
        fee_sats,
        vout: opt_u32(item, "vout")?,
        confirmations,
        block_hash,
        block_height,
        time: req_u64(item, "time")?,
        label: opt_string(item, "label")?,
    })
}

/// This parses `listunspent` and enforces both per-output and cumulative [`MAX_MONEY`] bounds.
pub(crate) fn parse_utxos(value: &Value) -> Result<Vec<CoreUtxo>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    let mut utxos = Vec::with_capacity(items.len());
    let mut total_sats = 0u64;
    for item in items {
        let utxo = parse_one_utxo(item)?;
        total_sats = total_sats
            .checked_add(utxo.amount_sats)
            .ok_or(CoreRpcError::AmountOverflow)?;
        if total_sats > MAX_MONEY {
            return Err(CoreRpcError::AmountOverflow);
        }
        utxos.push(utxo);
    }
    Ok(utxos)
}

/// This parses one output from `listunspent`.
fn parse_one_utxo(item: &Value) -> Result<CoreUtxo, CoreRpcError> {
    let amount_num = match item.get("amount") {
        Some(Value::Number(num)) => num,
        _ => return Err(CoreRpcError::InvalidResponse),
    };
    let script_pubkey =
        hex::decode(req_str(item, "scriptPubKey")?).map_err(|_| CoreRpcError::InvalidResponse)?;
    Ok(CoreUtxo {
        txid: Txid::from_hex(req_str(item, "txid")?)?,
        vout: req_u32(item, "vout")?,
        address: opt_string(item, "address")?,
        script_pubkey,
        amount_sats: parse_sats_u64(amount_num)?,
        confirmations: req_u64(item, "confirmations")?,
        spendable: req_bool(item, "spendable")?,
        solvable: req_bool(item, "solvable")?,
        safe: req_bool(item, "safe")?,
        desc: opt_string(item, "desc")?,
    })
}

/// This parses `/wallet/<name>` `gettransaction` and checks the reported `txid` string matches.
pub(crate) fn parse_wallet_tx_raw(
    value: &Value,
    expected_txid: Txid,
) -> Result<WalletTxRaw, CoreRpcError> {
    let txid = Txid::from_hex(req_str(value, "txid")?)?;
    if txid != expected_txid {
        return Err(CoreRpcError::InvalidResponse);
    }
    let confirmations = req_i64(value, "confirmations")?;
    let fee_sats = opt_sats_i64(value, "fee")?;
    let block_hash = opt_block_hash(value, "blockhash")?;
    let block_height = opt_u64(value, "blockheight")?;
    verify_tx_invariants(confirmations, block_hash, block_height, fee_sats)?;
    Ok(WalletTxRaw {
        txid,
        amount_sats: req_sats_i64(value, "amount")?,
        fee_sats,
        confirmations,
        block_hash,
        block_height,
        raw_tx: decode_non_empty_hex(req_str(value, "hex")?)?,
    })
}

/// This checks Core's confirmation-to-block invariant and rejects positive wallet fee values.
fn verify_tx_invariants(
    confirmations: i64,
    block_hash: Option<BlockHash>,
    block_height: Option<u64>,
    fee_sats: Option<i64>,
) -> Result<(), CoreRpcError> {
    let confirmed = confirmations > 0;
    if block_hash.is_some() != confirmed || block_height.is_some() != confirmed {
        return Err(CoreRpcError::InvalidResponse);
    }
    if fee_sats.is_some_and(|fee| fee > 0) {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(())
}

/// This extracts a required `u32` output index from a JSON object.
fn req_u32(value: &Value, key: &str) -> Result<u32, CoreRpcError> {
    u32::try_from(req_u64(value, key)?).map_err(|_| CoreRpcError::InvalidResponse)
}

/// This extracts an optional `u32` field, treating absent or `null` as `None`.
fn opt_u32(value: &Value, key: &str) -> Result<Option<u32>, CoreRpcError> {
    match opt_u64(value, key)? {
        None => Ok(None),
        Some(raw) => u32::try_from(raw)
            .map(Some)
            .map_err(|_| CoreRpcError::InvalidResponse),
    }
}

/// This extracts an optional 64-hex [`BlockHash`] field.
fn opt_block_hash(value: &Value, key: &str) -> Result<Option<BlockHash>, CoreRpcError> {
    match opt_string(value, key)? {
        None => Ok(None),
        Some(text) => BlockHash::from_hex(&text).map(Some),
    }
}
