//! Additional stateful RPC handlers for `listsinceblock` and `listdescriptors`.

use ofw_json::Value;

use super::handlers::{
    err_json, ok_json, PRUNED_BLOCK_HASH, PRUNED_TXID, UNPRUNED_BLOCK_HASH, UNPRUNED_TXID,
};

const CHANGE_TXID: &str = "4444444444444444444444444444444444444444444444444444444444444444";
const ORPHAN_TXID: &str = "5555555555555555555555555555555555555555555555555555555555555555";

pub fn handle_list_since_block(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    if !path.starts_with("/wallet/") {
        return err_json(id, -19, "Wallet path required");
    }
    let include_removed = match params.get(3) {
        Some(Value::Bool(flag)) => *flag,
        None | Some(Value::Null) => true,
        _ => return err_json(id, -8, "Invalid include_removed"),
    };
    let include_change = match params.get(4) {
        Some(Value::Bool(flag)) => *flag,
        None | Some(Value::Null) => false,
        _ => return err_json(id, -8, "Invalid include_change"),
    };
    let txs = since_block_txs_json(include_change);
    let body = if include_removed {
        let removed = format!(
            r#"[{{"txid":"{ORPHAN_TXID}","category":"orphan","amount":3.125,"confirmations":0,"time":1700000100}}]"#
        );
        format!(
            r#"{{"transactions":[{txs}],"removed":{removed},"lastblock":"{UNPRUNED_BLOCK_HASH}"}}"#
        )
    } else {
        format!(r#"{{"transactions":[{txs}],"lastblock":"{UNPRUNED_BLOCK_HASH}"}}"#)
    };
    ok_json(id, &body)
}

pub fn handle_list_descriptors(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(wallet) = path.strip_prefix("/wallet/") else {
        return err_json(id, -19, "Wallet path required");
    };
    if !matches!(params, [] | [Value::Bool(false)]) {
        return err_json(id, -8, "Expected private=false");
    }
    let body = format!(
        r#"{{"wallet_name":"{wallet}","descriptors":[{{"desc":"tr([01020304/86h/1h/0h]tpubExt/0/*)#11111111","timestamp":1700000000,"active":true,"internal":false,"range":[0,1000],"next":1,"next_index":1}},{{"desc":"tr([01020304/86h/1h/0h]tpubExt/1/*)#22222222","timestamp":1700000000,"active":true,"internal":true,"range":[0,1001],"next":2,"next_index":2}},{{"desc":"addr(tb1pexample)#33333333","timestamp":1700000010,"active":false}}]}}"#
    );
    ok_json(id, &body)
}

fn since_block_txs_json(include_change: bool) -> String {
    let base = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"receive","address":"tb1pexample","amount":0.29,"vout":0,"confirmations":70001,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800000,"time":1700000000}},{{"txid":"{UNPRUNED_TXID}","category":"send","amount":-0.005,"fee":-0.00001,"vout":0,"confirmations":0,"time":1700000010,"abandoned":true}}"#
    );
    if include_change {
        format!(
            r#"{base},{{"txid":"{CHANGE_TXID}","category":"receive","address":"tb1pchange","amount":0.004,"vout":1,"confirmations":3,"blockhash":"{UNPRUNED_BLOCK_HASH}","blockheight":869998,"time":1700000020}}"#
        )
    } else {
        base
    }
}
