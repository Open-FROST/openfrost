//! Loopback TCP tests for `listsinceblock` with `include_change`, `removed`, and byte caps.

#![forbid(unsafe_code)]

#[path = "loopback_mock/bounds.rs"]
mod bounds;
#[path = "loopback_mock/mod.rs"]
mod mock_bitcoind;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mock_bitcoind::handlers::{
    DETACHED_BLOCK_HASH, PRUNED_BLOCK_HASH, PRUNED_TXID, TIP_HEIGHT, UNPRUNED_BLOCK_HASH,
    UNPRUNED_TXID,
};
use mock_bitcoind::MockBitcoind;
use ofw_core_rpc::{
    AuthSource, BlockHash, CoreRpcClient, CoreRpcError, RpcLimits, TcpConnector, TxCategory,
};
use ofw_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct CookieFile {
    path: PathBuf,
}

impl CookieFile {
    fn write(contents: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ofw-core-rpc-since-{}-{id}.cookie",
            std::process::id()
        ));
        fs::write(&path, contents).expect("write cookie");
        Self { path }
    }
}

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn start_client(
    token: &str,
    limits: RpcLimits,
) -> (MockBitcoind, CookieFile, CoreRpcClient<TcpConnector>) {
    let cookie = CookieFile::write(&format!("__cookie__:{token}\n"));
    let server = MockBitcoind::start(&format!("__cookie__:{token}"));
    let connector = TcpConnector::new(server.addr, Duration::from_secs(2), Duration::from_secs(2))
        .expect("valid connector");
    let client = CoreRpcClient::new(
        connector,
        server.addr.to_string(),
        AuthSource::CookieFile(cookie.path.clone()),
        limits,
    )
    .expect("valid client");
    (server, cookie, client)
}

fn set_override(server: &MockBitcoind, json: String) {
    server.state.lock().expect("state").next_result_override = Some(json);
}

fn assert_since_counts(got: &ofw_core_rpc::SinceBlock, txs: usize, removed: usize) {
    assert_eq!((got.transactions.len(), got.removed.len()), (txs, removed));
}

#[test]
fn list_since_block_passes_all_flag_pairs_and_parses_change_pair() {
    let (server, _cookie, mut client) = start_client("since-ok-token", RpcLimits::DEFAULT);
    let detached = BlockHash::from_hex(DETACHED_BLOCK_HASH).expect("detached");
    let active = BlockHash::from_hex(UNPRUNED_BLOCK_HASH).expect("active");
    let both = client
        .list_since_block("openfrost-watch", Some(detached), 1, true, true)
        .unwrap();
    assert_change_pair(&both);
    let rem_only = client
        .list_since_block("openfrost-watch", Some(detached), 3, true, false)
        .unwrap();
    assert_since_counts(&rem_only, 1, 1);
    assert_conflicted_receive(&rem_only);
    let on_chain = client
        .list_since_block("openfrost-watch", Some(active), 2, true, false)
        .unwrap();
    assert_only_unconfirmed(&on_chain);
    let chg_only = client
        .list_since_block("openfrost-watch", None, 4, false, true)
        .unwrap();
    assert_since_counts(&chg_only, 4, 0);
    let neither = client
        .list_since_block("openfrost-watch", None, 6, false, false)
        .unwrap();
    assert_since_counts(&neither, 2, 0);
    assert_since_block_wire_params(&server);
    let parent = client.get_block_hash(TIP_HEIGHT - 1).unwrap();
    assert_eq!(on_chain.last_block, parent);
}

fn assert_only_unconfirmed(result: &ofw_core_rpc::SinceBlock) {
    assert_since_counts(result, 1, 0);
    assert_eq!(result.transactions[0].txid.to_hex(), UNPRUNED_TXID);
    assert_eq!(result.transactions[0].confirmations, 0);
}

fn assert_conflicted_receive(result: &ofw_core_rpc::SinceBlock) {
    let conflicted = &result.removed[0];
    assert_eq!(conflicted.category, TxCategory::Receive);
    assert!(conflicted.confirmations < 0);
    assert!(result
        .transactions
        .iter()
        .all(|tx| tx.txid != conflicted.txid));
}

fn assert_change_pair(both: &ofw_core_rpc::SinceBlock) {
    assert_since_counts(both, 3, 3);
    assert_eq!(both.transactions[0].abandoned, Some(true));
    let pair = &both.transactions[1..];
    assert_eq!(pair[0].category, TxCategory::Send);
    assert_eq!(pair[1].category, TxCategory::Receive);
    assert_eq!(pair[0].txid, pair[1].txid);
    assert_eq!(pair[0].vout, Some(0));
    assert_eq!(pair[1].vout, Some(0));
    assert_eq!(pair[0].amount_sats, -400_000);
    assert_eq!(pair[1].amount_sats, 400_000);
    assert_conflicted_receive(both);
    // The new chain confirms the change transaction from the detached block.
    assert_eq!(both.removed[1].confirmations, 3);
    assert_eq!(&both.removed[1..], pair);
    assert_eq!(both.last_block.to_hex(), UNPRUNED_BLOCK_HASH);
}

fn assert_since_block_wire_params(server: &MockBitcoind) {
    let rec = server.state.lock().expect("state").recorded.clone();
    assert_eq!(rec.len(), 5);
    assert_eq!(rec[0].path, "/wallet/openfrost-watch");
    assert_eq!(rec[0].method, "listsinceblock");
    let expected = [
        (Some(DETACHED_BLOCK_HASH), "1", true, true),
        (Some(DETACHED_BLOCK_HASH), "3", true, false),
        (Some(UNPRUNED_BLOCK_HASH), "2", true, false),
        (None, "4", false, true),
        (None, "6", false, false),
    ];
    for (call, (hash, conf, rem, chg)) in rec.iter().zip(expected) {
        let want_hash = hash.map_or(Value::Null, |h| Value::String(h.into()));
        assert_eq!(call.params[0], want_hash);
        assert_eq!(call.params[1].to_string(), conf);
        assert_eq!(call.params[2], Value::Bool(true));
        assert_eq!(call.params[3], Value::Bool(rem));
        assert_eq!(call.params[4], Value::Bool(chg));
    }
}

#[test]
fn list_since_block_reuses_the_cursor_at_the_change_height() {
    let (_server, _cookie, mut client) = start_client("cursor-token", RpcLimits::DEFAULT);
    let first = client.list_since_block("w", None, 3, true, true).unwrap();
    assert_since_counts(&first, 4, 0);
    assert_eq!(first.transactions[0].confirmations, 70_001);
    assert_ne!(first.last_block.to_hex(), UNPRUNED_BLOCK_HASH);
    assert_eq!(first.transactions[2].block_hash, Some(first.last_block));
    assert_eq!(first.transactions[2].confirmations, 3);

    let next = client
        .list_since_block("w", Some(first.last_block), 1, true, true)
        .unwrap();
    assert_only_unconfirmed(&next);
    assert_eq!(next.last_block.to_hex(), UNPRUNED_BLOCK_HASH);

    let deep = client
        .list_since_block("w", None, i32::MAX as u32, false, false)
        .unwrap();
    assert_since_counts(&deep, 2, 0);
    assert_eq!(deep.last_block, client.get_block_hash(0).unwrap());
}

#[test]
fn mock_empty_cursor_returns_the_same_history_as_null() {
    use mock_bitcoind::{handlers::dispatch, MockState};

    let reply = |cursor| {
        let mut state = MockState::default();
        dispatch(&mut state, "/wallet/w", 1, "listsinceblock", &[cursor])
    };
    let history = reply(Value::Null);
    assert_eq!(history.0, "200 OK");
    assert_eq!(reply(Value::String(String::new())), history);
    assert_ne!(reply(Value::String("x".into())).0, "200 OK");
}

#[test]
fn list_since_block_rejects_invalid_targets_before_sending() {
    let (server, _cookie, mut client) = start_client("since-target-token", RpcLimits::DEFAULT);
    let err_zero = client.list_since_block("w", None, 0, true, true);
    assert!(matches!(err_zero, Err(CoreRpcError::InvalidTarget)));
    let err_max = client.list_since_block("w", None, i32::MAX as u32 + 1, true, true);
    assert!(matches!(err_max, Err(CoreRpcError::InvalidTarget)));
    let err_wallet = client.list_since_block("", None, 1, true, true);
    assert!(matches!(err_wallet, Err(CoreRpcError::InvalidTarget)));
    assert!(server.state.lock().expect("state").recorded.is_empty());
}

fn malformed_since_shape_cases() -> Vec<(bool, String)> {
    let h = UNPRUNED_BLOCK_HASH;
    vec![
        (true, "[]".into()),
        (true, format!(r#"{{"removed":[],"lastblock":"{h}"}}"#)),
        (true, r#"{"transactions":[],"removed":[]}"#.into()),
        (
            true,
            r#"{"transactions":[],"removed":[],"lastblock":"x"}"#.into(),
        ),
        (true, format!(r#"{{"transactions":[],"lastblock":"{h}"}}"#)),
        (
            false,
            format!(r#"{{"transactions":[],"removed":"bad","lastblock":"{h}"}}"#),
        ),
    ]
}

fn malformed_since_entry_cases() -> Vec<(bool, String)> {
    let h = UNPRUNED_BLOCK_HASH;
    let tx = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"receive","amount":0.1,"confirmations":0,"time":1}}"#
    );
    let bad = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"orphan","amount":3.125,"confirmations":1,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":1,"time":1}}"#
    );
    let neg_ab = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"send","amount":-0.1,"confirmations":-1,"time":1,"abandoned":true}}"#
    );
    vec![
        (
            false,
            format!(r#"{{"transactions":[],"removed":[{tx}],"lastblock":"{h}"}}"#),
        ),
        (
            true,
            format!(r#"{{"transactions":[{bad}],"removed":[],"lastblock":"{h}"}}"#),
        ),
        (
            true,
            format!(r#"{{"transactions":[],"removed":[{bad}],"lastblock":"{h}"}}"#),
        ),
        (
            true,
            format!(r#"{{"transactions":[{neg_ab}],"removed":[],"lastblock":"{h}"}}"#),
        ),
    ]
}

#[test]
fn list_since_block_rejects_malformed_responses() {
    let (server, _cookie, mut client) = start_client("since-bad-token", RpcLimits::DEFAULT);
    let cases = malformed_since_shape_cases()
        .into_iter()
        .chain(malformed_since_entry_cases());
    for (include_removed, body) in cases {
        set_override(&server, body);
        let err = client
            .list_since_block("w", None, 1, include_removed, true)
            .expect_err("reject malformed");
        assert!(matches!(err, CoreRpcError::InvalidResponse));
    }
}

#[test]
fn list_since_block_enforces_response_byte_and_value_caps() {
    let mut http_cap = RpcLimits::DEFAULT;
    http_cap.http.max_body_bytes = 512;
    let (server, _cookie, mut client) = start_client("since-http-cap", http_cap);
    let pad = "a".repeat(600);
    set_override(
        &server,
        format!(
            r#"{{"transactions":[{{"txid":"{PRUNED_TXID}","category":"receive","amount":0.1,"confirmations":0,"time":1,"label":"{pad}"}}],"removed":[],"lastblock":"{UNPRUNED_BLOCK_HASH}"}}"#
        ),
    );
    assert!(matches!(
        client.list_since_block("w", None, 1, true, true),
        Err(CoreRpcError::Http(_))
    ));

    let mut json_cap = RpcLimits::DEFAULT;
    json_cap.json.max_values = 12;
    let (server2, _cookie2, mut client2) = start_client("since-json-cap", json_cap);
    assert!(matches!(
        client2.list_since_block("w", None, 1, true, true),
        Err(CoreRpcError::Json(_))
    ));
    assert_eq!(server2.state.lock().expect("state").recorded.len(), 1);
}
