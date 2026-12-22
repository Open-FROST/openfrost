//! Stateful JSON-RPC method handlers for the loopback mock `bitcoind` server.

use ofw_json::Value;

use super::{sync_handlers, MockState};

pub const PRUNED_BLOCK_HASH: &str =
    "0000000000000000000111111111111111111111111111111111111111111111";
pub const UNPRUNED_BLOCK_HASH: &str =
    "0000000000000000000222222222222222222222222222222222222222222222";
pub const DETACHED_BLOCK_HASH: &str =
    "0000000000000000000333333333333333333333333333333333333333333333";
pub const PRUNED_TXID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub const UNPRUNED_TXID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub const BROADCAST_TXID: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
pub const SAMPLE_RAW_TX: &str = "020000000100000000000000000000000000000000000000000000000000000000000000000000000000ffffffff0100e1f505000000000000000000";

const PRUNE_HEIGHT: u64 = 850_000;
pub const TIP_HEIGHT: u64 = 870_000;
pub(super) const PAYMENT_HEIGHT: u64 = 800_000;

pub fn dispatch(
    state: &mut MockState,
    path: &str,
    id: u64,
    method: &str,
    params: &[Value],
) -> (&'static str, String) {
    if let Some(raw_result) = state.next_result_override.take() {
        return ok_json(id, &raw_result);
    }
    match method {
        "getblockchaininfo" => ok_json(id, &blockchain_info_json()),
        "getblockhash" => handle_get_block_hash(id, params),
        "listwallets" => ok_json(id, &wallet_list_json(&state.wallets)),
        "loadwallet" => handle_load_wallet(state, id, params),
        "createwallet" => handle_create_wallet(state, id, params),
        "getwalletinfo" => ok_json(id, r#"{"private_keys_enabled":false,"descriptors":true}"#),
        "importdescriptors" => handle_import_descriptors(id, params),
        "rescanblockchain" => handle_rescan(id, params),
        "gettransaction" => handle_get_wallet_tx(path, id, params),
        "getrawtransaction" => handle_get_raw_tx(id, params),
        "listunspent" => handle_list_unspent(state.overflow_utxos, id),
        "listtransactions" => ok_json(id, &list_transactions_json()),
        "listsinceblock" => sync_handlers::handle_list_since_block(path, id, params),
        "listdescriptors" => sync_handlers::handle_list_descriptors(path, id, params),
        "estimatesmartfee" => handle_estimate_fee(id, params),
        "sendrawtransaction" => ok_json(id, &format!(r#""{BROADCAST_TXID}""#)),
        _ => err_json(id, -32601, "Method not found"),
    }
}

fn blockchain_info_json() -> String {
    format!(
        r#"{{"chain":"signet","blocks":{TIP_HEIGHT},"headers":{TIP_HEIGHT},"bestblockhash":"{UNPRUNED_BLOCK_HASH}","initialblockdownload":false,"pruned":true,"pruneheight":{PRUNE_HEIGHT}}}"#
    )
}

fn handle_get_block_hash(id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(Value::Number(num)) = params.first() else {
        return err_json(id, -8, "Missing block height");
    };
    match num.as_u64() {
        Some(height) if height <= TIP_HEIGHT => {
            ok_json(id, &format!(r#""{}""#, block_hash(height)))
        }
        _ => err_json(id, -8, "Block height out of range"),
    }
}

// Encode other heights directly so the mock can recognize any cursor it returns.
pub(super) fn block_hash(height: u64) -> String {
    match height {
        PAYMENT_HEIGHT => PRUNED_BLOCK_HASH.into(),
        TIP_HEIGHT => UNPRUNED_BLOCK_HASH.into(),
        _ => format!("{height:064x}"),
    }
}

fn wallet_list_json(wallets: &[String]) -> String {
    Value::Array(wallets.iter().cloned().map(Value::String).collect()).to_string()
}

fn handle_load_wallet(state: &MockState, id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(Value::String(name)) = params.first() else {
        return err_json(id, -8, "Missing wallet name");
    };
    if state.wallets.iter().any(|w| w == name) {
        ok_json(id, &format!(r#"{{"name":"{name}"}}"#))
    } else {
        err_json(id, -18, "Requested wallet does not exist or is not loaded")
    }
}

fn handle_create_wallet(
    state: &mut MockState,
    id: u64,
    params: &[Value],
) -> (&'static str, String) {
    let Some(Value::String(name)) = params.first() else {
        return err_json(id, -8, "Missing wallet name");
    };
    let valid_flags = matches!(
        params.get(1..7),
        Some([
            Value::Bool(true),
            Value::Bool(true),
            Value::String(pass),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(true),
        ]) if pass.is_empty()
    );
    if !valid_flags {
        return err_json(id, -8, "Unexpected createwallet flags");
    }
    state.wallets.push(name.clone());
    ok_json(id, &format!(r#"{{"name":"{name}"}}"#))
}

fn handle_import_descriptors(id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(Value::Array(items)) = params.first() else {
        return err_json(id, -8, "Missing descriptor list");
    };
    for item in items {
        let is_now = matches!(item.get("timestamp"), Some(Value::String(s)) if s == "now");
        if !is_now {
            return err_json(id, -1, "Can't rescan beyond pruned data");
        }
    }
    let results = vec![r#"{"success":true}"#; items.len()].join(",");
    ok_json(id, &format!("[{results}]"))
}

fn handle_rescan(id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(Value::Number(num)) = params.first() else {
        return err_json(id, -8, "Missing start height");
    };
    let Some(start) = num.as_u64() else {
        return err_json(id, -8, "Invalid start height");
    };
    if start < PRUNE_HEIGHT {
        return err_json(id, -1, "Can't rescan beyond pruned data");
    }
    ok_json(
        id,
        &format!(r#"{{"start_height":{start},"stop_height":{TIP_HEIGHT}}}"#),
    )
}

fn handle_get_wallet_tx(path: &str, id: u64, params: &[Value]) -> (&'static str, String) {
    if !path.starts_with("/wallet/") {
        return err_json(id, -19, "Wallet path required");
    }
    let Some(Value::String(txid)) = params.first() else {
        return err_json(id, -8, "Missing txid");
    };
    ok_json(
        id,
        &format!(
            r#"{{"txid":"{txid}","amount":0.01500000,"fee":-0.00000250,"confirmations":70001,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800000,"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
    )
}

fn handle_get_raw_tx(id: u64, params: &[Value]) -> (&'static str, String) {
    let Some(Value::String(txid)) = params.first() else {
        return err_json(id, -8, "Missing txid");
    };
    if txid == PRUNED_TXID {
        err_json(id, -1, "Block not available")
    } else {
        ok_json(id, &format!(r#""{SAMPLE_RAW_TX}""#))
    }
}

fn handle_list_unspent(overflow: bool, id: u64) -> (&'static str, String) {
    if overflow {
        return ok_json(
            id,
            &format!(
                r#"[{{"txid":"{PRUNED_TXID}","vout":0,"scriptPubKey":"512000","amount":15000000.00000000,"confirmations":10,"spendable":false,"solvable":true,"safe":true}},{{"txid":"{UNPRUNED_TXID}","vout":1,"scriptPubKey":"512001","amount":10000000.00000000,"confirmations":5,"spendable":false,"solvable":true,"safe":true}}]"#
            ),
        );
    }
    ok_json(
        id,
        &format!(
            r#"[{{"txid":"{PRUNED_TXID}","vout":0,"address":"tb1pexample","scriptPubKey":"512000","amount":0.29,"confirmations":70001,"spendable":true,"solvable":true,"safe":true,"desc":"tr(...)#abcd"}}]"#
        ),
    )
}

fn list_transactions_json() -> String {
    format!(
        r#"[{{"txid":"{PRUNED_TXID}","category":"receive","address":"tb1pexample","amount":0.29,"vout":0,"confirmations":70001,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800000,"time":1700000000,"label":"deposit"}},{{"txid":"{UNPRUNED_TXID}","category":"send","amount":-0.00500000,"fee":-0.00001234,"vout":1,"confirmations":-2,"time":1700003600}}]"#
    )
}

fn handle_estimate_fee(id: u64, params: &[Value]) -> (&'static str, String) {
    let target = params
        .first()
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64(),
            _ => None,
        })
        .unwrap_or(0);
    match target {
        1 => ok_json(
            id,
            r#"{"errors":["Insufficient data or no feerate found"],"blocks":2}"#,
        ),
        2 => ok_json(id, r#"{"feerate":1e-05,"blocks":2}"#),
        _ => ok_json(id, r#"{"feerate":0.00025310,"blocks":6}"#),
    }
}

pub(super) fn ok_json(id: u64, result: &str) -> (&'static str, String) {
    (
        "200 OK",
        format!(r#"{{"result":{result},"error":null,"id":{id}}}"#),
    )
}

pub(super) fn err_json(id: u64, code: i64, message: &str) -> (&'static str, String) {
    (
        "500 Internal Server Error",
        format!(r#"{{"result":null,"error":{{"code":{code},"message":"{message}"}},"id":{id}}}"#),
    )
}
