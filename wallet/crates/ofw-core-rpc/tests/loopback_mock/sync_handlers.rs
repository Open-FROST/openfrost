//! Additional stateful RPC handlers for `listsinceblock` and `listdescriptors`.

use ofw_json::Value;

use super::handlers::{
    err_json, ok_json, DETACHED_BLOCK_HASH, PRUNED_BLOCK_HASH, PRUNED_TXID, UNPRUNED_BLOCK_HASH,
    UNPRUNED_TXID,
};

const CHANGE_TXID: &str = "4444444444444444444444444444444444444444444444444444444444444444";
const ORPHAN_TXID: &str = "5555555555555555555555555555555555555555555555555555555555555555";

fn bool_param(params: &[Value], idx: usize, default: bool) -> Option<bool> {
    match params.get(idx) {
        Some(Value::Bool(flag)) => Some(*flag),
        None | Some(Value::Null) => Some(default),
        _ => None,
    }
}

fn parse_since_cursor(params: &[Value]) -> Result<bool, &'static str> {
    match params.first() {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(s)) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Ok(s == DETACHED_BLOCK_HASH)
        }
        Some(Value::String(_)) => Err("blockhash must be hexadecimal string"),
        Some(_) => Err("JSON value is not a string as expected"),
    }
}

pub fn handle_list_since_block(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    if !path.starts_with("/wallet/") {
        return err_json(id, -19, "Wallet path required");
    }
    let detached = match parse_since_cursor(params) {
        Ok(flag) => flag,
        Err(msg) => return err_json(id, -8, msg),
    };
    let Some(include_removed) = bool_param(params, 3, true) else {
        return err_json(id, -8, "Invalid include_removed");
    };
    let Some(include_change) = bool_param(params, 4, false) else {
        return err_json(id, -8, "Invalid include_change");
    };
    let txs = since_block_txs_json(include_change);
    let body = if include_removed {
        let rem = if detached {
            format!(
                r#"[{{"txid":"{ORPHAN_TXID}","category":"orphan","amount":3.125,"confirmations":0,"time":1700000100}}]"#
            )
        } else {
            "[]".into()
        };
        format!(r#"{{"transactions":[{txs}],"removed":{rem},"lastblock":"{UNPRUNED_BLOCK_HASH}"}}"#)
    } else {
        format!(r#"{{"transactions":[{txs}],"lastblock":"{UNPRUNED_BLOCK_HASH}"}}"#)
    };
    ok_json(id, &body)
}

pub fn handle_list_descriptors(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(raw_wallet) = path.strip_prefix("/wallet/") else {
        return err_json(id, -19, "Wallet path required");
    };
    if !matches!(params, [] | [Value::Bool(false)]) {
        return err_json(id, -8, "Expected private=false");
    }
    let Some(wallet) = percent_decode_wallet(raw_wallet) else {
        return err_json(id, -18, "Invalid wallet path encoding");
    };
    let wallet_json = Value::String(wallet).to_string();
    let body = format!(
        r#"{{"wallet_name":{wallet_json},"descriptors":[{{"desc":"tr([01020304/86h/1h/0h]tpubExt/0/*)#11111111","timestamp":1700000000,"active":true,"internal":false,"range":[0,1000],"next":1,"next_index":1}},{{"desc":"tr([01020304/86h/1h/0h]tpubExt/1/*)#22222222","timestamp":1700000000,"active":true,"internal":true,"range":[0,1001],"next":2,"next_index":2}},{{"desc":"addr(tb1pexample)#33333333","timestamp":1700000010,"active":false}}]}}"#
    );
    ok_json(id, &body)
}

fn percent_decode_wallet(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = (bytes.get(i + 1).copied()? as char).to_digit(16)?;
            let lo = (bytes.get(i + 2).copied()? as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn since_block_txs_json(include_change: bool) -> String {
    let base = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"receive","address":"tb1pexample","amount":0.29,"vout":0,"confirmations":70001,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800000,"time":1700000000,"abandoned":false}},{{"txid":"{UNPRUNED_TXID}","category":"send","amount":-0.005,"fee":-0.00001,"vout":0,"confirmations":0,"time":1700000010,"abandoned":true}}"#
    );
    if include_change {
        format!(
            r#"{base},{{"txid":"{CHANGE_TXID}","category":"send","address":"tb1pchange","amount":-0.004,"fee":-0.00001,"vout":1,"confirmations":3,"blockhash":"{UNPRUNED_BLOCK_HASH}","blockheight":869998,"time":1700000020,"abandoned":false}},{{"txid":"{CHANGE_TXID}","category":"receive","address":"tb1pchange","amount":0.004,"vout":1,"confirmations":3,"blockhash":"{UNPRUNED_BLOCK_HASH}","blockheight":869998,"time":1700000020,"abandoned":false}}"#
        )
    } else {
        base
    }
}
