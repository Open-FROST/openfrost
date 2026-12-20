//! Additional stateful RPC handlers for `listsinceblock` and `listdescriptors`.

use ofw_json::Value;

use super::handlers::{
    block_hash, err_json, ok_json, DETACHED_BLOCK_HASH, PAYMENT_HEIGHT, PRUNED_BLOCK_HASH,
    PRUNED_TXID, TIP_HEIGHT, UNPRUNED_BLOCK_HASH, UNPRUNED_TXID,
};

const CHANGE_HEIGHT: u64 = TIP_HEIGHT - 2;
const FORK_HEIGHT: u64 = CHANGE_HEIGHT - 1;
const CHANGE_TXID: &str = "4444444444444444444444444444444444444444444444444444444444444444";
const CONFLICTED_TXID: &str = "5555555555555555555555555555555555555555555555555555555555555555";

fn bool_param(params: &[Value], idx: usize, default: bool) -> Option<bool> {
    match params.get(idx) {
        Some(Value::Bool(flag)) => Some(*flag),
        None | Some(Value::Null) => Some(default),
        _ => None,
    }
}

#[derive(Default)]
struct Cursor {
    height: Option<u64>,
    detached: bool,
}

fn parse_since_cursor(params: &[Value]) -> Result<Cursor, (i64, &'static str)> {
    let hash = match params.first() {
        None | Some(Value::Null) => return Ok(Cursor::default()),
        Some(Value::String(s)) if s.is_empty() => return Ok(Cursor::default()),
        Some(Value::String(s)) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => s,
        _ => return Err((-8, "Expected a hexadecimal block hash")),
    };
    let height = match hash.as_str() {
        DETACHED_BLOCK_HASH => FORK_HEIGHT,
        PRUNED_BLOCK_HASH => PAYMENT_HEIGHT,
        UNPRUNED_BLOCK_HASH => TIP_HEIGHT,
        _ => u64::from_str_radix(hash, 16)
            .ok()
            .filter(|&h| h <= TIP_HEIGHT && hash.eq_ignore_ascii_case(&block_hash(h)))
            .ok_or((-5, "Block not found"))?,
    };
    Ok(Cursor {
        height: Some(height),
        detached: hash == DETACHED_BLOCK_HASH,
    })
}

fn last_block(params: &[Value]) -> Option<String> {
    let target = match params.get(1) {
        Some(Value::Number(n)) => n.as_u64().filter(|&t| (1..=i32::MAX as u64).contains(&t))?,
        None | Some(Value::Null) => 1,
        _ => return None,
    };
    Some(block_hash(TIP_HEIGHT.saturating_sub(target - 1)))
}

pub fn handle_list_since_block(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    if !path.starts_with("/wallet/") {
        return err_json(id, -19, "Wallet path required");
    }
    let cursor = match parse_since_cursor(params) {
        Ok(cursor) => cursor,
        Err((code, msg)) => return err_json(id, code, msg),
    };
    let Some(last) = last_block(params) else {
        return err_json(id, -8, "Invalid target_confirmations");
    };
    let Some(include_removed) = bool_param(params, 3, true) else {
        return err_json(id, -8, "Invalid include_removed");
    };
    let Some(include_change) = bool_param(params, 4, false) else {
        return err_json(id, -8, "Invalid include_change");
    };
    let txs = since_block_txs_json(cursor.height, include_change);
    let removed = if include_removed {
        let entries = removed_json(cursor.detached, include_change);
        format!(r#","removed":[{entries}]"#)
    } else {
        String::new()
    };
    ok_json(
        id,
        &format!(r#"{{"transactions":[{txs}]{removed},"lastblock":"{last}"}}"#),
    )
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

fn since_block_txs_json(cursor: Option<u64>, include_change: bool) -> String {
    let mut entries = Vec::new();
    if cursor.is_none_or(|height| height < PAYMENT_HEIGHT) {
        let depth = TIP_HEIGHT + 1 - PAYMENT_HEIGHT;
        entries.push(format!(
            r#"{{"txid":"{PRUNED_TXID}","category":"receive","address":"tb1pexample","amount":0.29,"vout":0,"confirmations":{depth},"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":{PAYMENT_HEIGHT},"time":1700000000,"abandoned":false}}"#
        ));
    }
    entries.push(format!(
        r#"{{"txid":"{UNPRUNED_TXID}","category":"send","amount":-0.005,"fee":-0.00001,"vout":0,"confirmations":0,"time":1700000010,"abandoned":true}}"#
    ));
    if include_change && cursor.is_none_or(|height| height < CHANGE_HEIGHT) {
        entries.push(change_pair_json());
    }
    entries.join(",")
}

fn removed_json(detached: bool, include_change: bool) -> String {
    if !detached {
        return String::new();
    }
    // Core excludes receives with negative confirmations from the ordinary list.
    let conflicted = format!(
        r#"{{"txid":"{CONFLICTED_TXID}","category":"receive","amount":0.01,"vout":0,"confirmations":-1,"time":1700000100,"abandoned":false}}"#
    );
    if include_change {
        format!("{conflicted},{}", change_pair_json())
    } else {
        conflicted
    }
}

fn change_pair_json() -> String {
    let hash = block_hash(CHANGE_HEIGHT);
    let depth = TIP_HEIGHT + 1 - CHANGE_HEIGHT;
    let fields = format!(
        r#""txid":"{CHANGE_TXID}","address":"tb1pchange","vout":0,"confirmations":{depth},"blockhash":"{hash}","blockheight":{CHANGE_HEIGHT},"time":1700000020,"abandoned":false"#
    );
    format!(
        r#"{{{fields},"category":"send","amount":-0.004,"fee":-0.00001}},{{{fields},"category":"receive","amount":0.004}}"#
    )
}
