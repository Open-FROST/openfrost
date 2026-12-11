//! This module parses typed Bitcoin Core JSON-RPC responses strictly.

use ofw_json::Value;

use crate::error::sanitize_ascii;
use crate::{BlockHash, ChainInfo, ChainNetwork, CoreRpcError};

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
    let pruned = req_bool(value, "pruned")?;
    let prune_height = if pruned {
        Some(req_u64(value, "pruneheight")?)
    } else {
        None
    };
    Ok(ChainInfo {
        chain: expected_net,
        blocks: req_u64(value, "blocks")?,
        headers: req_u64(value, "headers")?,
        best_block_hash: BlockHash::from_hex(req_str(value, "bestblockhash")?)?,
        initial_block_download: req_bool(value, "initialblockdownload")?,
        pruned,
        prune_height,
    })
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

/// This extracts a required string field from a JSON object.
pub(crate) fn req_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, CoreRpcError> {
    match value.get(key) {
        Some(Value::String(text)) => Ok(text.as_str()),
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

/// This extracts a required boolean field from a JSON object.
pub(crate) fn req_bool(value: &Value, key: &str) -> Result<bool, CoreRpcError> {
    match value.get(key) {
        Some(Value::Bool(flag)) => Ok(*flag),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}
