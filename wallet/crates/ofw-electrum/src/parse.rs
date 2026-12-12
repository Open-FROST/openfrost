//! This module parses Electrum v1.4 RPC method payloads into typed values.

use std::collections::BTreeSet;

use ofw_codec::hex;
use ofw_json::Value;

use crate::error::sanitize_rpc_message;
use crate::merkle::MAX_MERKLE_DEPTH;
use crate::types::decode_32_hex;
use crate::{
    ElectrumError, ElectrumUtxo, HeaderTip, HeadersChunk, HistoryItem, MerkleProof, ScriptBalance,
    StatusHash, Txid, MAX_MONEY,
};

/// One `blockchain.block.headers` call requests or accepts at most 2,016 headers.
pub const MAX_HEADERS_PER_CALL: u32 = 2_016;

/// Raw decoded transactions stay within 4 MiB, covering 4M WU Bitcoin witness transactions.
pub const MAX_RAW_TX_BYTES: usize = 4 * 1024 * 1024;

/// Every serialized Bitcoin block header is 80 bytes long.
const HEADER_BYTES: usize = 80;

/// Minimum Electrum protocol version requested during `server.version` negotiation.
pub(crate) const ELECTRUM_MIN_VERSION: &str = "1.4";

/// Maximum Electrum protocol version requested during `server.version` negotiation.
pub(crate) const ELECTRUM_MAX_VERSION: &str = "1.4.2";

/// Parses the 2-element `[server_software, protocol_version]` reply from `server.version`.
pub(crate) fn parse_server_version(val: &Value) -> Result<(String, String), ElectrumError> {
    let Value::Array(items) = val else {
        return Err(ElectrumError::Protocol);
    };
    let [Value::String(software), Value::String(protocol)] = items.as_slice() else {
        return Err(ElectrumError::Protocol);
    };
    if !matches!(protocol.as_str(), "1.4" | "1.4.0" | "1.4.1" | "1.4.2") {
        return Err(ElectrumError::Protocol);
    }
    Ok((sanitize_rpc_message(software), protocol.clone()))
}

/// Parses a `{"height": u64, "hex": 160-hex}` block header object.
pub(crate) fn parse_header_tip(val: &Value) -> Result<HeaderTip, ElectrumError> {
    let height = required_u64(val, "height")?;
    let hex_str = required_str(val, "hex")?;
    if hex_str.len() != HEADER_BYTES * 2 {
        return Err(ElectrumError::Protocol);
    }
    let decoded = hex::decode(hex_str).map_err(|_| ElectrumError::Protocol)?;
    let header: [u8; HEADER_BYTES] = decoded.try_into().map_err(|_| ElectrumError::Protocol)?;
    Ok(HeaderTip { height, header })
}

/// Parses a `blockchain.block.headers` chunk and verifies exact count and byte length.
pub(crate) fn parse_headers_chunk(
    val: &Value,
    requested: u32,
) -> Result<HeadersChunk, ElectrumError> {
    let count = required_u32(val, "count")?;
    let max = required_u32(val, "max")?;
    if max == 0 || count > requested || count > max || count > MAX_HEADERS_PER_CALL {
        return Err(ElectrumError::Protocol);
    }
    let hex_str = required_str(val, "hex")?;
    let expected_bytes = usize::try_from(count)
        .ok()
        .and_then(|n| n.checked_mul(HEADER_BYTES))
        .ok_or(ElectrumError::Protocol)?;
    if hex_str.len() != expected_bytes * 2 {
        return Err(ElectrumError::Protocol);
    }
    let raw = hex::decode(hex_str).map_err(|_| ElectrumError::Protocol)?;
    let mut headers = Vec::with_capacity(count as usize);
    for chunk in raw.chunks_exact(HEADER_BYTES) {
        let header: [u8; HEADER_BYTES] = chunk.try_into().map_err(|_| ElectrumError::Protocol)?;
        headers.push(header);
    }
    Ok(HeadersChunk {
        count,
        headers,
        max,
    })
}

/// Parses `null` or a 64-hex scripthash status string.
pub(crate) fn parse_optional_status(val: &Value) -> Result<Option<StatusHash>, ElectrumError> {
    match val {
        Value::Null => Ok(None),
        Value::String(hex_str) => Ok(Some(StatusHash::from_hex(hex_str)?)),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Parses a `blockchain.scripthash.get_history` array within `max_items`.
pub(crate) fn parse_history(
    val: &Value,
    max_items: usize,
) -> Result<Vec<HistoryItem>, ElectrumError> {
    let Value::Array(items) = val else {
        return Err(ElectrumError::Protocol);
    };
    if items.len() > max_items {
        return Err(ElectrumError::Protocol);
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(parse_history_item(item)?);
    }
    Ok(out)
}

/// Parses one history entry with `height >= -1` and optional `fee <= MAX_MONEY`.
fn parse_history_item(val: &Value) -> Result<HistoryItem, ElectrumError> {
    let txid = Txid::from_hex(required_str(val, "tx_hash")?)?;
    let height = required_i64(val, "height")?;
    if height < -1 {
        return Err(ElectrumError::Protocol);
    }
    let fee = match val.get("fee") {
        None => None,
        Some(fee_val) => Some(parse_sats_u64(fee_val)?),
    };
    Ok(HistoryItem { txid, height, fee })
}

/// Parses `blockchain.scripthash.listunspent`, rejecting duplicate outpoints and `MAX_MONEY` overflow.
pub(crate) fn parse_utxos(
    val: &Value,
    max_items: usize,
) -> Result<Vec<ElectrumUtxo>, ElectrumError> {
    let Value::Array(items) = val else {
        return Err(ElectrumError::Protocol);
    };
    if items.len() > max_items {
        return Err(ElectrumError::Protocol);
    }
    let mut seen = BTreeSet::new();
    let mut total: u64 = 0;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let utxo = parse_one_utxo(item)?;
        if !seen.insert((utxo.txid, utxo.vout)) {
            return Err(ElectrumError::Protocol);
        }
        total = total
            .checked_add(utxo.value_sats)
            .ok_or(ElectrumError::AmountOverflow)?;
        if total > MAX_MONEY {
            return Err(ElectrumError::AmountOverflow);
        }
        out.push(utxo);
    }
    Ok(out)
}

/// Parses one UTXO entry with bounded `value_sats <= MAX_MONEY`.
fn parse_one_utxo(val: &Value) -> Result<ElectrumUtxo, ElectrumError> {
    let txid = Txid::from_hex(required_str(val, "tx_hash")?)?;
    let vout = required_u32(val, "tx_pos")?;
    let height = required_u64(val, "height")?;
    let value_val = val.get("value").ok_or(ElectrumError::Protocol)?;
    let value_sats = parse_sats_u64(value_val)?;
    Ok(ElectrumUtxo {
        txid,
        vout,
        height,
        value_sats,
    })
}

/// Parses `blockchain.scripthash.get_balance` and checks that net balance stays in `0..=MAX_MONEY`.
pub(crate) fn parse_balance(val: &Value) -> Result<ScriptBalance, ElectrumError> {
    let conf_val = val.get("confirmed").ok_or(ElectrumError::Protocol)?;
    let unconf_val = val.get("unconfirmed").ok_or(ElectrumError::Protocol)?;
    let confirmed_sats = parse_sats_u64(conf_val)?;
    let unconfirmed_sats = parse_sats_i64(unconf_val)?;
    let net = i128::from(confirmed_sats) + i128::from(unconfirmed_sats);
    if !(0..=i128::from(MAX_MONEY)).contains(&net) {
        return Err(ElectrumError::AmountOverflow);
    }
    Ok(ScriptBalance {
        confirmed_sats,
        unconfirmed_sats,
    })
}

/// Parses `blockchain.transaction.get_merkle` and reverses display-hex siblings to internal order.
pub(crate) fn parse_merkle_proof(
    val: &Value,
    expected_height: u64,
) -> Result<MerkleProof, ElectrumError> {
    let block_height = required_u64(val, "block_height")?;
    if block_height != expected_height {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    let pos = required_u64(val, "pos")?;
    let Some(Value::Array(raw_branch)) = val.get("merkle") else {
        return Err(ElectrumError::Protocol);
    };
    if raw_branch.len() > MAX_MERKLE_DEPTH || (raw_branch.is_empty() && pos != 0) {
        return Err(ElectrumError::InvalidMerkleProof);
    }
    let merkle = raw_branch
        .iter()
        .map(parse_internal_hash)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MerkleProof {
        block_height,
        merkle,
        pos,
    })
}

/// Decodes a 64-hex display-order hash JSON string and reverses it into internal byte order.
fn parse_internal_hash(entry: &Value) -> Result<[u8; 32], ElectrumError> {
    let Value::String(hex_str) = entry else {
        return Err(ElectrumError::Protocol);
    };
    let mut bytes = decode_32_hex(hex_str)?;
    bytes.reverse();
    Ok(bytes)
}

/// Reads a required UTF-8 string member from a JSON object.
fn required_str<'a>(obj: &'a Value, key: &str) -> Result<&'a str, ElectrumError> {
    match obj.get(key) {
        Some(Value::String(text)) => Ok(text.as_str()),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Reads a required unsigned 64-bit integer member from a JSON object.
fn required_u64(obj: &Value, key: &str) -> Result<u64, ElectrumError> {
    match obj.get(key) {
        Some(Value::Number(num)) => num.as_u64().ok_or(ElectrumError::Protocol),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Reads a required unsigned 32-bit integer member from a JSON object.
fn required_u32(obj: &Value, key: &str) -> Result<u32, ElectrumError> {
    u32::try_from(required_u64(obj, key)?).map_err(|_| ElectrumError::Protocol)
}

/// Reads a required signed 64-bit integer member from a JSON object.
fn required_i64(obj: &Value, key: &str) -> Result<i64, ElectrumError> {
    match obj.get(key) {
        Some(Value::Number(num)) => num.as_i64().ok_or(ElectrumError::Protocol),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Parses an unsigned satoshi integer within `0..=MAX_MONEY`.
fn parse_sats_u64(val: &Value) -> Result<u64, ElectrumError> {
    let Value::Number(num) = val else {
        return Err(ElectrumError::Protocol);
    };
    let sats = num.as_u64().ok_or(ElectrumError::AmountOverflow)?;
    if sats > MAX_MONEY {
        return Err(ElectrumError::AmountOverflow);
    }
    Ok(sats)
}

/// Parses a signed satoshi integer within `-MAX_MONEY..=MAX_MONEY`.
fn parse_sats_i64(val: &Value) -> Result<i64, ElectrumError> {
    let Value::Number(num) = val else {
        return Err(ElectrumError::Protocol);
    };
    let sats = num.as_i64().ok_or(ElectrumError::AmountOverflow)?;
    if sats.unsigned_abs() > MAX_MONEY {
        return Err(ElectrumError::AmountOverflow);
    }
    Ok(sats)
}
