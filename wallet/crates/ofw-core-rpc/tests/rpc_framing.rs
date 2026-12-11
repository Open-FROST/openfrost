//! Integration tests for JSON-RPC framing, limits, 401 reload, and watch-only wallets.

#![forbid(unsafe_code)]

mod common;

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use common::{chain_json, http_reply, static_client, CannedConnector};
use ofw_core_rpc::{
    encode_wallet_path, AuthSource, ChainNetwork, CoreRpcClient, CoreRpcError, RpcAuth, RpcLimits,
    TcpConnector,
};
use ofw_http::HttpError;
use ofw_json::ErrorKind;
use ofw_secret::Secret;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_cookie(contents: &[u8]) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "ofw-core-rpc-fr-{}-{id}.cookie",
        std::process::id()
    ));
    fs::write(&path, contents).expect("write cookie");
    path
}

#[test]
fn wallet_path_percent_encodes_reserved_and_control_bytes() {
    assert_eq!(
        encode_wallet_path("a/b?c#d").expect("encodes"),
        "/wallet/a%2Fb%3Fc%23d"
    );
    assert_eq!(
        encode_wallet_path("%20 a\n\r\0").expect("encodes"),
        "/wallet/%2520%20a%0A%0D%00"
    );
    assert_eq!(
        encode_wallet_path("w-0_9.a~Z").expect("unreserved"),
        "/wallet/w-0_9.a~Z"
    );
    assert_eq!(encode_wallet_path(&"w".repeat(64)).expect("fits").len(), 72);
    for bad in ["", ".", "..", &"w".repeat(65)] {
        assert!(matches!(
            encode_wallet_path(bad),
            Err(CoreRpcError::InvalidTarget)
        ));
    }
}

#[test]
fn host_and_connector_validation_rejects_bad_targets() {
    let addr: SocketAddr = "127.0.0.1:8332".parse().expect("addr");
    assert!(matches!(
        TcpConnector::new(addr, Duration::ZERO, Duration::from_secs(1)),
        Err(CoreRpcError::InvalidTarget)
    ));
    assert!(matches!(
        TcpConnector::new(addr, Duration::from_secs(1), Duration::ZERO),
        Err(CoreRpcError::InvalidTarget)
    ));
    for host in ["", "u@127.0.0.1", "127.0.0.1/x", "127.0.0.1?q", "a b"] {
        let pw = Secret::from_bytes(b"pass");
        let auth = AuthSource::Static(RpcAuth::user_password("user", &pw).expect("auth"));
        let (conn, _) = CannedConnector::new(Vec::new());
        assert!(matches!(
            CoreRpcClient::new(conn, host, auth, RpcLimits::DEFAULT),
            Err(CoreRpcError::InvalidTarget)
        ));
    }
}

#[test]
fn json_rpc_framing_rejects_bad_ids() {
    let cases = [
        r#"{"result":{},"error":null,"id":2}"#,
        r#"{"result":{},"error":null,"id":null}"#,
        r#"{"result":null,"error":{"code":-1,"message":"err"},"id":null}"#,
        r#"{"result":{},"error":null,"id":"1"}"#,
        r#"{"result":{},"error":null,"id":1.0}"#,
        r#"{"result":{},"error":null}"#,
    ];
    for body in cases {
        let (mut cli, _) = static_client(vec![http_reply("200 OK", body)], RpcLimits::DEFAULT);
        assert!(matches!(
            cli.get_blockchain_info(ChainNetwork::Signet),
            Err(CoreRpcError::IdMismatch)
        ));
    }
}

#[test]
fn json_rpc_framing_rejects_batches_mixed_fields_and_requests() {
    let cases = [
        ("200 OK", r#"[{"result":{},"error":null,"id":1}]"#),
        (
            "200 OK",
            r#"{"result":{},"error":{"code":-1,"message":"x"},"id":1}"#,
        ),
        ("200 OK", r#"{"method":"ping","id":1,"result":{}}"#),
        (
            "500 Internal Server Error",
            r#"{"result":{},"error":null,"id":1}"#,
        ),
        ("302 Found", r#"{"result":{},"error":null,"id":1}"#),
    ];
    for (status, body) in cases {
        let (mut cli, _) = static_client(vec![http_reply(status, body)], RpcLimits::DEFAULT);
        assert!(matches!(
            cli.get_blockchain_info(ChainNetwork::Signet),
            Err(CoreRpcError::InvalidResponse)
        ));
    }
}

#[test]
fn oversized_body_and_excessive_json_values_are_rejected() {
    let mut lim = RpcLimits::DEFAULT;
    lim.http.max_body_bytes = 64;
    let big = format!(r#"{{"result":"{}","error":null,"id":1}}"#, "a".repeat(100));
    let (mut c1, _) = static_client(vec![http_reply("200 OK", &big)], lim);
    assert!(matches!(
        c1.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::Http(HttpError::BodyTooLarge))
    ));

    let mut val_lim = RpcLimits::DEFAULT;
    val_lim.json.max_values = 4;
    let many = r#"{"result":[1,2,3,4,5],"error":null,"id":1}"#;
    let (mut c2, _) = static_client(vec![http_reply("200 OK", many)], val_lim);
    assert!(matches!(
        c2.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::Json(err)) if err.kind == ErrorKind::TooLarge
    ));
}

#[test]
fn cookie_reloads_once_on_401() {
    let path = temp_cookie(b"__cookie__:oldpass\n");
    let rotate = path.clone();
    let (mut conn, cap) = CannedConnector::new(vec![
        http_reply("401 Unauthorized", ""),
        http_reply("200 OK", &chain_json("signet", 2)),
    ]);
    conn.on_connect = Some(Box::new(move |n| {
        if n == 1 {
            fs::write(&rotate, b"__cookie__:newpass\n").expect("rotate");
        }
    }));
    let auth = AuthSource::CookieFile(path.clone());
    let mut cli = CoreRpcClient::new(conn, "127.0.0.1:38332", auth, RpcLimits::DEFAULT).unwrap();
    assert!(!format!("{cli:?}").contains("newpass"));
    assert_eq!(
        cli.get_blockchain_info(ChainNetwork::Signet)
            .expect("ok")
            .blocks,
        10
    );
    assert_eq!(cap.lock().expect("cap").len(), 2);
    let _ = fs::remove_file(path);
}

#[test]
fn repeated_401_and_static_401_never_loop() {
    let path = temp_cookie(b"__cookie__:stale\n");
    let (conn, cap) = CannedConnector::new(vec![
        http_reply("401 Unauthorized", ""),
        http_reply("401 Unauthorized", ""),
    ]);
    let auth = AuthSource::CookieFile(path.clone());
    let mut cli = CoreRpcClient::new(conn, "127.0.0.1:38332", auth, RpcLimits::DEFAULT).unwrap();
    assert!(matches!(
        cli.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::Unauthorized)
    ));
    assert_eq!(cap.lock().expect("cap").len(), 2);
    let _ = fs::remove_file(path);

    let (mut s_cli, s_cap) =
        static_client(vec![http_reply("401 Unauthorized", "")], RpcLimits::DEFAULT);
    assert!(matches!(
        s_cli.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::Unauthorized)
    ));
    assert_eq!(s_cap.lock().expect("cap").len(), 1);
}

#[test]
fn wrong_network_and_missing_pruneheight_are_refused() {
    let (mut cli, _) = static_client(
        vec![http_reply("200 OK", &chain_json("main", 1))],
        RpcLimits::DEFAULT,
    );
    assert!(matches!(
        cli.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::WrongNetwork {
            expected: ChainNetwork::Signet,
            ref actual,
        }) if actual == "main"
    ));

    let missing_prune = format!(
        r#"{{"result":{{"chain":"signet","blocks":10,"headers":10,"bestblockhash":"{}","initialblockdownload":false,"pruned":true}},"error":null,"id":1}}"#,
        common::SAMPLE_HASH
    );
    let (mut cli2, _) = static_client(
        vec![http_reply("200 OK", &missing_prune)],
        RpcLimits::DEFAULT,
    );
    assert!(matches!(
        cli2.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::InvalidResponse)
    ));
}

#[test]
fn watch_wallet_refuses_private_keys_or_legacy_format() {
    for bad in [
        r#"{"result":{"private_keys_enabled":true,"descriptors":true},"error":null,"id":2}"#,
        r#"{"result":{"private_keys_enabled":false,"descriptors":false},"error":null,"id":2}"#,
    ] {
        let (mut cli, cap) = static_client(
            vec![
                http_reply("200 OK", r#"{"result":["a/b?c#d"],"error":null,"id":1}"#),
                http_reply("200 OK", bad),
            ],
            RpcLimits::DEFAULT,
        );
        assert!(matches!(
            cli.ensure_watch_wallet("a/b?c#d"),
            Err(CoreRpcError::NotWatchOnlyDescriptorWallet)
        ));
        let req2 = String::from_utf8(cap.lock().expect("cap")[1].clone()).expect("utf8");
        assert!(req2.starts_with("POST /wallet/a%2Fb%3Fc%23d HTTP/1.1\r\n"));
    }
}

#[test]
fn watch_wallet_creates_blank_watch_only_descriptor_wallet_on_missing() {
    let (mut cli, cap) = static_client(
        vec![
            http_reply("200 OK", r#"{"result":[],"error":null,"id":1}"#),
            http_reply(
                "500 Internal Server Error",
                r#"{"result":null,"error":{"code":-18,"message":"missing"},"id":2}"#,
            ),
            http_reply(
                "200 OK",
                r#"{"result":{"name":"watch"},"error":null,"id":3}"#,
            ),
            http_reply(
                "200 OK",
                r#"{"result":{"private_keys_enabled":false,"descriptors":true},"error":null,"id":4}"#,
            ),
        ],
        RpcLimits::DEFAULT,
    );
    cli.ensure_watch_wallet("watch")
        .expect("watch wallet ready");
    let req3 = String::from_utf8(cap.lock().expect("cap")[2].clone()).expect("utf8");
    assert!(req3.contains(r#""method":"createwallet""#));
    assert!(req3.contains(r#""params":["watch",true,true,"",false,true,true]"#));
}

#[test]
fn default_limits_accept_large_witness_transaction_over_4_mib() {
    let raw_len = 2_600_000;
    let hex_tx = "ab".repeat(raw_len);
    let body = format!(r#"{{"result":"{hex_tx}","error":null,"id":1}}"#);
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
    let txid = ofw_core_rpc::Txid::from_hex(common::SAMPLE_HASH).expect("txid");
    let decoded = cli
        .get_raw_transaction(txid, None)
        .expect("5.2 MB hex witness tx fits under 10 MiB default limit");
    assert_eq!(decoded.len(), raw_len);
    assert!(decoded.iter().all(|&byte| byte == 0xab));
}
