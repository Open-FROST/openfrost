//! This module implements Bitcoin Core's `listdescriptors` RPC call and strict response parsing.

use std::fmt;

use ofw_json::Value;

use crate::import_codec::MAX_DERIVATION_INDEX;
use crate::parse::{opt_bool, req_bool, req_str, req_u64};
use crate::parse_tx::opt_u32;
use crate::rpc::encode_wallet_path;
use crate::transport::Connector;
use crate::{CoreRpcClient, CoreRpcError};

/// This describes one output descriptor returned by Bitcoin Core's `listdescriptors` RPC.
///
/// Its [`fmt::Debug`] omits the descriptor text to avoid logging wallet keys.
#[derive(Clone, PartialEq, Eq)]
pub struct ListedDescriptor {
    /// This is the checksummed descriptor string stored by Bitcoin Core.
    pub desc: String,
    /// This is the descriptor creation time as a Unix timestamp in seconds.
    pub timestamp: u64,
    /// This is `true` when Bitcoin Core actively derives addresses from this descriptor.
    pub active: bool,
    /// This is `Some(true)` for active change descriptors and `Some(false)` for receive ones.
    pub internal: Option<bool>,
    /// This is the inclusive `(start, end)` derivation index range for ranged descriptors.
    pub range: Option<(u32, u32)>,
    /// This is the next derivation index for ranged descriptors.
    pub next_index: Option<u32>,
}

impl fmt::Debug for ListedDescriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListedDescriptor")
            .field("timestamp", &self.timestamp)
            .field("active", &self.active)
            .field("internal", &self.internal)
            .field("range", &self.range)
            .field("next_index", &self.next_index)
            .finish_non_exhaustive()
    }
}

impl<C: Connector> CoreRpcClient<C> {
    /// `list_descriptors` lists public descriptors in `wallet` with each descriptor's range and
    /// next index.
    ///
    /// This call always passes `private = false` and verifies that Bitcoin Core's `wallet_name`
    /// matches `wallet`.
    ///
    /// # Errors
    ///
    /// Invalid wallet names return [`CoreRpcError::InvalidTarget`]. Mismatched wallet names or
    /// malformed descriptor fields return [`CoreRpcError::InvalidResponse`].
    pub fn list_descriptors(
        &mut self,
        wallet: &str,
    ) -> Result<Vec<ListedDescriptor>, CoreRpcError> {
        let wallet_path = encode_wallet_path(wallet)?;
        let params = vec![Value::Bool(false)];
        let limits = self.limits();
        let value = self.call(&wallet_path, "listdescriptors", params, limits)?;
        parse_listed_descriptors(&value, wallet)
    }
}

/// This parses a `listdescriptors` reply object and checks that `wallet_name` matches.
fn parse_listed_descriptors(
    value: &Value,
    expected_wallet: &str,
) -> Result<Vec<ListedDescriptor>, CoreRpcError> {
    if req_str(value, "wallet_name")? != expected_wallet {
        return Err(CoreRpcError::InvalidResponse);
    }
    let Some(Value::Array(items)) = value.get("descriptors") else {
        return Err(CoreRpcError::InvalidResponse);
    };
    items.iter().map(parse_one_descriptor).collect()
}

/// This parses one descriptor entry from `listdescriptors`.
fn parse_one_descriptor(item: &Value) -> Result<ListedDescriptor, CoreRpcError> {
    let desc = req_str(item, "desc")?;
    if desc.is_empty() {
        return Err(CoreRpcError::InvalidResponse);
    }
    let has_wildcard = desc.contains('*');
    let timestamp = req_u64(item, "timestamp")?;
    let active = req_bool(item, "active")?;
    let internal = opt_bool(item, "internal")?;
    if active != internal.is_some() || (active && !has_wildcard) {
        return Err(CoreRpcError::InvalidResponse);
    }
    let range = parse_opt_range(item)?;
    let next_index = parse_opt_next_index(item, range)?;
    if range.is_some() != has_wildcard || next_index.is_some() != has_wildcard {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(ListedDescriptor {
        desc: desc.to_owned(),
        timestamp,
        active,
        internal,
        range,
        next_index,
    })
}

/// This parses an optional inclusive `[start, end]` range array within `0..=2^31 - 1`.
fn parse_opt_range(item: &Value) -> Result<Option<(u32, u32)>, CoreRpcError> {
    let Some(raw) = item.get("range") else {
        return Ok(None);
    };
    match raw {
        Value::Null => Ok(None),
        Value::Array(pair) if pair.len() == 2 => {
            let start = json_to_u32(&pair[0])?;
            let end = json_to_u32(&pair[1])?;
            if start > end || end > MAX_DERIVATION_INDEX {
                return Err(CoreRpcError::InvalidResponse);
            }
            Ok(Some((start, end)))
        }
        _ => Err(CoreRpcError::InvalidResponse),
    }
}

/// This reads `next_index` and its compatibility alias `next` and verifies range bounds.
fn parse_opt_next_index(
    item: &Value,
    range: Option<(u32, u32)>,
) -> Result<Option<u32>, CoreRpcError> {
    let next_idx = opt_u32(item, "next_index")?;
    let next_alias = opt_u32(item, "next")?;
    if let (Some(a), Some(b)) = (next_idx, next_alias) {
        if a != b {
            return Err(CoreRpcError::InvalidResponse);
        }
    }
    let next = next_idx.or(next_alias);
    if let Some(idx) = next {
        let Some((start, end)) = range else {
            return Err(CoreRpcError::InvalidResponse);
        };
        if u64::from(idx) < u64::from(start) || u64::from(idx) > u64::from(end) + 1 {
            return Err(CoreRpcError::InvalidResponse);
        }
    }
    Ok(next)
}

/// This converts a JSON integer into `u32`.
fn json_to_u32(value: &Value) -> Result<u32, CoreRpcError> {
    let Value::Number(num) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    num.as_u64()
        .and_then(|raw| u32::try_from(raw).ok())
        .ok_or(CoreRpcError::InvalidResponse)
}
