//! Pure-Rust loopback Electrum v1.4 mock JSON-RPC server running over any `Read + Write`.

#![forbid(unsafe_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ofw_json::{Limits, Value};

/// Block #170 raw 80-byte header hex for end-to-end Merkle SPV tests.
pub const BLOCK_170_HEADER_HEX: &str =
    "0100000055bd840a78798ad0da853f68974f3d183e2bd1db6a842c1feecf222a00000000\
     ff104ccb05421ab93e63f8c3ce5c2c2e9dbb37de2764b3a3175c8166562cac7d51b96a49ffff001d283e9e70";

/// Block #170 coinbase txid in display hex (pos 0).
pub const BLOCK_170_TX0: &str = "b1fea52486ce0c62bb442b530a3f0132b826c74e473d1f2c220bfa78111c5082";

/// Block #170 Hal Finney txid in display hex (pos 1).
pub const BLOCK_170_TX1: &str = "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16";

/// Status digest pushed after `blockchain.scripthash.subscribe`.
pub const PUSH_STATUS_HEX: &str =
    "4444444444444444444444444444444444444444444444444444444444444444";

/// Serves Electrum v1.4 requests over `stream` until EOF, counting handled RPCs in `rpc_count`.
pub fn serve_electrum<S: Read + Write>(stream: S, rpc_count: Arc<AtomicUsize>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        let Ok(n) = reader.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        rpc_count.fetch_add(1, Ordering::SeqCst);
        let replies = build_replies(line.trim_end());
        let writer = reader.get_mut();
        for reply in replies {
            if writer.write_all(reply.as_bytes()).is_err() || writer.write_all(b"\n").is_err() {
                return;
            }
        }
        let _ = writer.flush();
    }
}

/// Serves `server.version` and then stalls silently to test `ElectrumTimeouts.request`.
pub fn serve_stall_after_version<S: Read + Write>(stream: S, stall: Duration) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let reply = r#"{"jsonrpc":"2.0","id":1,"result":["MockElectrum","1.4"]}"#;
    let writer = reader.get_mut();
    let _ = writer.write_all(reply.as_bytes());
    let _ = writer.write_all(b"\n");
    let _ = writer.flush();
    line.clear();
    let _ = reader.read_line(&mut line);
    thread::sleep(stall);
}

/// Serves `server.version`, then trickles one byte every `step` ms to test aggregate deadlines.
pub fn serve_trickle_after_version<S: Read + Write>(stream: S, step: Duration, count: usize) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let writer = reader.get_mut();
    let _ = writer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":[\"Mock\",\"1.4\"]}\n");
    let _ = writer.flush();
    line.clear();
    let _ = reader.read_line(&mut line);
    let writer = reader.get_mut();
    for _ in 0..count {
        thread::sleep(step);
        if writer.write_all(b" ").is_err() || writer.flush().is_err() {
            break;
        }
    }
}

fn build_replies(req_text: &str) -> Vec<String> {
    let Ok(val) = ofw_json::parse(req_text.as_bytes(), Limits::default()) else {
        return Vec::new();
    };
    let id = val
        .get("id")
        .and_then(|v| match v {
            Value::Number(num) => num.as_u64(),
            _ => None,
        })
        .unwrap_or(0);
    let method = match val.get("method") {
        Some(Value::String(m)) => m.as_str(),
        _ => "",
    };
    let params = match val.get("params") {
        Some(Value::Array(items)) => items.as_slice(),
        _ => &[],
    };
    dispatch_method(id, method, params)
}

fn dispatch_method(id: u64, method: &str, params: &[Value]) -> Vec<String> {
    match method {
        "server.version" => vec![ok(id, r#"["MockElectrum 1.0","1.4"]"#)],
        "server.ping" => vec![ok(id, "null")],
        "blockchain.headers.subscribe" => vec![ok(
            id,
            &format!(r#"{{"height":170,"hex":"{BLOCK_170_HEADER_HEX}"}}"#),
        )],
        "blockchain.scripthash.subscribe" => reply_scripthash_sub(id, params),
        _ => dispatch_query(id, method),
    }
}

fn dispatch_query(id: u64, method: &str) -> Vec<String> {
    let body = match method {
        "blockchain.scripthash.get_history" => format!(
            r#"[{{"tx_hash":"{BLOCK_170_TX1}","height":170}},{{"tx_hash":"{BLOCK_170_TX0}","height":-1,"fee":250}}]"#
        ),
        "blockchain.scripthash.listunspent" => format!(
            r#"[{{"tx_hash":"{BLOCK_170_TX1}","tx_pos":0,"height":170,"value":1000000000}}]"#
        ),
        "blockchain.scripthash.get_balance" => {
            r#"{"confirmed":1000000000,"unconfirmed":-5000}"#.to_owned()
        }
        "blockchain.transaction.get" => r#""01000000deadbeef""#.to_owned(),
        "blockchain.transaction.get_merkle" => {
            format!(r#"{{"block_height":170,"merkle":["{BLOCK_170_TX0}"],"pos":1}}"#)
        }
        "blockchain.estimatefee" => "1e-05".to_owned(),
        "blockchain.transaction.broadcast" => format!(r#""{BLOCK_170_TX1}""#),
        _ => {
            return vec![format!(
                r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":-32601,"message":"unknown"}}}}"#
            )];
        }
    };
    vec![ok(id, &body)]
}

fn reply_scripthash_sub(id: u64, params: &[Value]) -> Vec<String> {
    let sh = match params.first() {
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    };
    let push = format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.scripthash.subscribe","params":["{sh}","{PUSH_STATUS_HEX}"]}}"#
    );
    vec![ok(id, "null"), push]
}

fn ok(id: u64, result_json: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result_json}}}"#)
}
