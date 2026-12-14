//! This module parses wallet transaction and UTXO lists from Bitcoin Core JSON-RPC replies.

use std::collections::BTreeSet;

use ofw_codec::hex;
use ofw_json::Value;

use crate::amount::{parse_sats_u64, MAX_MONEY};
use crate::parse::{
    decode_non_empty_hex, opt_bool, opt_sats_i64, opt_string, opt_u64, req_bool, req_i64,
    req_sats_i64, req_str, req_u64,
};
use crate::{BlockHash, CoreRpcError, CoreUtxo, TxCategory, Txid, WalletTxEntry, WalletTxRaw};

/// Bitcoin Core treats coinbase outputs as immature until 101 confirmations.
const COINBASE_MATURITY: i64 = 100;

/// This parses `listtransactions` and `listsinceblock` entries, preserving negative confirmations.
pub(crate) fn parse_tx_entries(value: &Value) -> Result<Vec<WalletTxEntry>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    items.iter().map(parse_one_tx_entry).collect()
}

/// This parses one entry from `listtransactions` or `listsinceblock`.
fn parse_one_tx_entry(item: &Value) -> Result<WalletTxEntry, CoreRpcError> {
    let category = parse_tx_category(req_str(item, "category")?)?;
    let confirmations = req_i64(item, "confirmations")?;
    let block_hash = opt_block_hash(item, "blockhash")?;
    let block_height = opt_u64(item, "blockheight")?;
    let abandoned = opt_bool(item, "abandoned")?;
    verify_tx_invariants(confirmations, block_hash, block_height, abandoned)?;
    verify_category_confirmations(category, confirmations)?;
    let meta = parse_conflict_meta(item)?;
    Ok(WalletTxEntry {
        txid: Txid::from_hex(req_str(item, "txid")?)?,
        category,
        address: opt_string(item, "address")?,
        amount_sats: req_sats_i64(item, "amount")?,
        fee_sats: opt_sats_i64(item, "fee")?,
        vout: opt_u32(item, "vout")?,
        confirmations,
        block_hash,
        block_height,
        time: req_u64(item, "time")?,
        label: opt_string(item, "label")?,
        replaced_by_txid: meta.replaced_by_txid,
        wallet_conflicts: meta.wallet_conflicts,
        mempool_conflicts: meta.mempool_conflicts,
        trusted: meta.trusted,
        abandoned,
    })
}

/// This parses `listunspent`, rejecting duplicate outpoints, out-of-range confirmations, and
/// per-output or cumulative [`MAX_MONEY`] overflow.
pub(crate) fn parse_utxos(
    value: &Value,
    min_conf: u32,
    max_conf: u32,
) -> Result<Vec<CoreUtxo>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    let mut seen = BTreeSet::new();
    let mut utxos = Vec::with_capacity(items.len());
    let mut total_sats = 0u64;
    let conf_range = u64::from(min_conf)..=u64::from(max_conf);
    for item in items {
        let utxo = parse_one_utxo(item)?;
        if !conf_range.contains(&utxo.confirmations) || !seen.insert((utxo.txid, utxo.vout)) {
            return Err(CoreRpcError::InvalidResponse);
        }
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
    let block_hash = opt_block_hash(value, "blockhash")?;
    let block_height = opt_u64(value, "blockheight")?;
    let abandoned = parse_raw_abandoned(value)?;
    verify_tx_invariants(confirmations, block_hash, block_height, abandoned)?;
    let meta = parse_conflict_meta(value)?;
    Ok(WalletTxRaw {
        txid,
        amount_sats: req_sats_i64(value, "amount")?,
        fee_sats: opt_sats_i64(value, "fee")?,
        confirmations,
        block_hash,
        block_height,
        raw_tx: decode_non_empty_hex(req_str(value, "hex")?)?,
        replaced_by_txid: meta.replaced_by_txid,
        wallet_conflicts: meta.wallet_conflicts,
        mempool_conflicts: meta.mempool_conflicts,
        trusted: meta.trusted,
        abandoned,
    })
}

/// This checks Bitcoin Core's confirmation, block-presence, and abandonment invariants.
fn verify_tx_invariants(
    confirmations: i64,
    block_hash: Option<BlockHash>,
    block_height: Option<u64>,
    abandoned: Option<bool>,
) -> Result<(), CoreRpcError> {
    let confirmed = confirmations > 0;
    if block_hash.is_some() != confirmed
        || block_height.is_some() != confirmed
        || (abandoned == Some(true) && confirmations != 0)
    {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(())
}

/// This maps Bitcoin Core's category string into a typed [`TxCategory`].
fn parse_tx_category(raw: &str) -> Result<TxCategory, CoreRpcError> {
    match raw {
        "send" => Ok(TxCategory::Send),
        "receive" => Ok(TxCategory::Receive),
        "generate" => Ok(TxCategory::Generate),
        "immature" => Ok(TxCategory::Immature),
        "orphan" => Ok(TxCategory::Orphan),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This checks that coinbase category labels match Bitcoin Core's confirmation depth rules.
fn verify_category_confirmations(
    category: TxCategory,
    confirmations: i64,
) -> Result<(), CoreRpcError> {
    let valid = match category {
        TxCategory::Send | TxCategory::Receive => true,
        TxCategory::Orphan => confirmations <= 0,
        TxCategory::Immature => (1..=COINBASE_MATURITY).contains(&confirmations),
        TxCategory::Generate => confirmations > COINBASE_MATURITY,
    };
    if valid {
        Ok(())
    } else {
        Err(CoreRpcError::InvalidResponse)
    }
}

/// This reads `abandoned` from `gettransaction`'s `details` array and optional top-level field.
fn parse_raw_abandoned(value: &Value) -> Result<Option<bool>, CoreRpcError> {
    let top = opt_bool(value, "abandoned")?;
    let from_details = parse_details_abandoned(value)?;
    if let (Some(a), Some(b)) = (top, from_details) {
        if a != b {
            return Err(CoreRpcError::InvalidResponse);
        }
    }
    Ok(top.or(from_details))
}

/// This extracts a consistent optional `abandoned` flag across `gettransaction`'s `details` array.
fn parse_details_abandoned(value: &Value) -> Result<Option<bool>, CoreRpcError> {
    let Some(raw) = value.get("details") else {
        return Ok(None);
    };
    let Value::Array(items) = raw else {
        return match raw {
            Value::Null => Ok(None),
            _ => Err(CoreRpcError::InvalidResponse),
        };
    };
    let mut found = None;
    for entry in items {
        if !matches!(entry, Value::Object(_)) {
            return Err(CoreRpcError::InvalidResponse);
        }
        if let Some(flag) = opt_bool(entry, "abandoned")? {
            if found.is_some_and(|prev| prev != flag) {
                return Err(CoreRpcError::InvalidResponse);
            }
            found = Some(flag);
        }
    }
    Ok(found)
}

/// This parses optional RBF replacement, conflict id lists, and `trusted` metadata.
struct ConflictMeta {
    replaced_by_txid: Option<Txid>,
    wallet_conflicts: Vec<Txid>,
    mempool_conflicts: Vec<Txid>,
    trusted: Option<bool>,
}

/// This parses optional RBF replacement, wallet or mempool conflicts, and `trusted` metadata.
fn parse_conflict_meta(value: &Value) -> Result<ConflictMeta, CoreRpcError> {
    let replaced_by_txid = match opt_string(value, "replaced_by_txid")? {
        None => None,
        Some(text) => Some(Txid::from_hex(&text)?),
    };
    Ok(ConflictMeta {
        replaced_by_txid,
        wallet_conflicts: parse_opt_txid_list(value, "walletconflicts")?,
        mempool_conflicts: parse_opt_txid_list(value, "mempoolconflicts")?,
        trusted: opt_bool(value, "trusted")?,
    })
}

/// This parses an optional array of 64-hex txids, deduplicating entries while keeping order.
fn parse_opt_txid_list(value: &Value, key: &str) -> Result<Vec<Txid>, CoreRpcError> {
    let Some(raw) = value.get(key) else {
        return Ok(Vec::new());
    };
    match raw {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::with_capacity(items.len());
            for entry in items {
                let Value::String(text) = entry else {
                    return Err(CoreRpcError::InvalidResponse);
                };
                let txid = Txid::from_hex(text)?;
                if seen.insert(txid) {
                    out.push(txid);
                }
            }
            Ok(out)
        }
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts a required `u32` output index from a JSON object.
fn req_u32(value: &Value, key: &str) -> Result<u32, CoreRpcError> {
    u32::try_from(req_u64(value, key)?).map_err(|_| CoreRpcError::InvalidResponse)
}

/// This extracts an optional `u32` field, treating absent or `null` as `None`.
pub(crate) fn opt_u32(value: &Value, key: &str) -> Result<Option<u32>, CoreRpcError> {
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
