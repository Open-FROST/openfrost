//! This module parses typed Bitcoin Core JSON-RPC responses strictly.

use ofw_codec::hex;
use ofw_json::Value;

use crate::amount::{parse_feerate_sat_per_kvb, parse_sats_i64};
use crate::error::sanitize_ascii;
use crate::{BlockHash, ChainInfo, ChainNetwork, CoreRpcError, FeeEstimate};

/// Reported network names truncate at 64 printable ASCII characters inside errors.
const MAX_CHAIN_NAME_LEN: usize = 64;

/// This parses `getblockchaininfo` and verifies that the node runs `expected_net`.
pub(crate) fn parse_chain_info(
    value: &Value,
    expected_net: ChainNetwork,
) -> Result<ChainInfo, CoreRpcError> {
    let actual_chain = req_str(value, "chain")?;
    if actual_chain != expected_net.core_chain_name() {
        return Err(CoreRpcError::WrongNetwork {
            expected: expected_net,
            actual: sanitize_ascii(actual_chain, MAX_CHAIN_NAME_LEN),
        });
    }
    let blocks = req_u64(value, "blocks")?;
    if blocks > i32::MAX as u64 {
        return Err(CoreRpcError::InvalidResponse);
    }
    let pruned = req_bool(value, "pruned")?;
    let prune_height = parse_prune_height(value, blocks, pruned)?;
    Ok(ChainInfo {
        chain: expected_net,
        blocks,
        headers: parse_chain_headers(value)?,
        best_block_hash: BlockHash::from_hex(req_str(value, "bestblockhash")?)?,
        initial_block_download: req_bool(value, "initialblockdownload")?,
        pruned,
        prune_height,
    })
}

/// This parses `headers`, mapping Bitcoin Core's `-1` unknown-header sentinel to `None`.
fn parse_chain_headers(value: &Value) -> Result<Option<u64>, CoreRpcError> {
    let Some(Value::Number(num)) = value.get("headers") else {
        return Err(CoreRpcError::InvalidResponse);
    };
    if let Some(count) = num.as_u64() {
        return Ok(Some(count));
    }
    if num.as_i64() == Some(-1) {
        return Ok(None);
    }
    Err(CoreRpcError::InvalidResponse)
}

/// This reads `pruneheight` when pruned and refuses heights above `blocks`.
fn parse_prune_height(
    value: &Value,
    blocks: u64,
    pruned: bool,
) -> Result<Option<u64>, CoreRpcError> {
    if !pruned {
        return Ok(None);
    }
    let height = req_u64(value, "pruneheight")?;
    if height > blocks {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(Some(height))
}

/// This parses `listwallets` into wallet name strings.
pub(crate) fn parse_wallet_names(value: &Value) -> Result<Vec<String>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(name) = item else {
            return Err(CoreRpcError::InvalidResponse);
        };
        names.push(name.clone());
    }
    Ok(names)
}

/// This verifies that `getwalletinfo` describes a watch-only descriptor wallet.
pub(crate) fn verify_watch_only_wallet_info(value: &Value) -> Result<(), CoreRpcError> {
    let private_keys_enabled = req_bool(value, "private_keys_enabled")?;
    let descriptors = req_bool(value, "descriptors")?;
    if private_keys_enabled || !descriptors {
        return Err(CoreRpcError::NotWatchOnlyDescriptorWallet);
    }
    Ok(())
}

/// This verifies `rescanblockchain` started at `expected_start` and returns `stop_height`.
///
/// Bitcoin Core returns `"stop_height": null` when no blocks were scanned, mapped to `Ok(None)`.
/// An absent `"stop_height"` key or a height above `i32::MAX` returns `InvalidResponse`.
pub(crate) fn verify_rescan_reply(
    value: &Value,
    expected_start: u64,
) -> Result<Option<u64>, CoreRpcError> {
    let start = req_u64(value, "start_height")?;
    let stop = match value.get("stop_height") {
        Some(Value::Null) => None,
        Some(Value::Number(num)) => Some(num.as_u64().ok_or(CoreRpcError::InvalidResponse)?),
        _ => return Err(CoreRpcError::InvalidResponse),
    };
    if start != expected_start
        || stop.is_some_and(|height| height < start || height > i32::MAX as u64)
    {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(stop)
}

/// This parses `estimatesmartfee` into a positive rate or [`FeeEstimate::Unavailable`].
pub(crate) fn parse_fee_estimate(value: &Value) -> Result<FeeEstimate, CoreRpcError> {
    let blocks = req_u64(value, "blocks")?;
    if !(1..=1008).contains(&blocks) {
        return Err(CoreRpcError::InvalidResponse);
    }
    let has_errors = !matches!(value.get("errors"), None | Some(Value::Null));
    match value.get("feerate") {
        Some(Value::Number(num)) => {
            if has_errors {
                return Err(CoreRpcError::InvalidResponse);
            }
            Ok(FeeEstimate::Rate {
                sat_per_kvb: parse_feerate_sat_per_kvb(num)?,
                blocks,
            })
        }
        None | Some(Value::Null) => match value.get("errors") {
            Some(Value::Array(errs)) if !errs.is_empty() && errs.iter().all(is_json_string) => {
                Ok(FeeEstimate::Unavailable)
            }
            _ => Err(CoreRpcError::InvalidResponse),
        },
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This decodes a non-empty hex string into raw bytes.
pub(crate) fn decode_non_empty_hex(text: &str) -> Result<Vec<u8>, CoreRpcError> {
    if text.is_empty() {
        return Err(CoreRpcError::InvalidResponse);
    }
    hex::decode(text).map_err(|_| CoreRpcError::InvalidResponse)
}

/// This checks whether a JSON value is a string.
fn is_json_string(value: &Value) -> bool {
    matches!(value, Value::String(_))
}

/// This extracts a required string field from a JSON object.
pub(crate) fn req_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, CoreRpcError> {
    match value.get(key) {
        Some(Value::String(text)) => Ok(text.as_str()),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts an optional string field, treating absent or `null` as `None`.
pub(crate) fn opt_string(value: &Value, key: &str) -> Result<Option<String>, CoreRpcError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts a required unsigned integer field from a JSON object.
pub(crate) fn req_u64(value: &Value, key: &str) -> Result<u64, CoreRpcError> {
    match value.get(key) {
        Some(Value::Number(num)) => num.as_u64().ok_or(CoreRpcError::InvalidResponse),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts an optional unsigned integer field, treating absent or `null` as `None`.
pub(crate) fn opt_u64(value: &Value, key: &str) -> Result<Option<u64>, CoreRpcError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => num.as_u64().map(Some).ok_or(CoreRpcError::InvalidResponse),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts a required signed integer field from a JSON object.
pub(crate) fn req_i64(value: &Value, key: &str) -> Result<i64, CoreRpcError> {
    match value.get(key) {
        Some(Value::Number(num)) => num.as_i64().ok_or(CoreRpcError::InvalidResponse),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts a required boolean field from a JSON object.
pub(crate) fn req_bool(value: &Value, key: &str) -> Result<bool, CoreRpcError> {
    match value.get(key) {
        Some(Value::Bool(flag)) => Ok(*flag),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts an optional boolean field, treating absent or `null` as `None`.
pub(crate) fn opt_bool(value: &Value, key: &str) -> Result<Option<bool>, CoreRpcError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts a required signed BTC amount field in exact satoshis.
pub(crate) fn req_sats_i64(value: &Value, key: &str) -> Result<i64, CoreRpcError> {
    match value.get(key) {
        Some(Value::Number(num)) => parse_sats_i64(num),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This extracts an optional signed BTC amount field in exact satoshis.
pub(crate) fn opt_sats_i64(value: &Value, key: &str) -> Result<Option<i64>, CoreRpcError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => parse_sats_i64(num).map(Some),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}
