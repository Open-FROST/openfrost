//! Loopback TCP tests for `listdescriptors` parsing, redaction, and response caps.

#![forbid(unsafe_code)]

#[path = "loopback_mock/mod.rs"]
mod mock_bitcoind;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mock_bitcoind::MockBitcoind;
use ofw_core_rpc::{
    AuthSource, CoreRpcClient, CoreRpcError, ListedDescriptor, RpcLimits, TcpConnector,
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
            "ofw-core-rpc-descs-{}-{id}.cookie",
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

fn assert_default_descriptors(descs: &[ListedDescriptor]) {
    assert_eq!(descs.len(), 3);
    assert!(descs[0].active);
    assert_eq!(descs[0].internal, Some(false));
    assert_eq!(descs[0].range, Some((0, 1000)));
    assert_eq!(descs[0].next_index, Some(1));
    assert_eq!(descs[1].internal, Some(true));
    assert_eq!(descs[1].range, Some((0, 1001)));
    assert_eq!(descs[1].next_index, Some(2));
    assert!(!descs[2].active);
    assert_eq!(descs[2].internal, None);
    assert_eq!(descs[2].range, None);
    assert_eq!(descs[2].next_index, None);
}

#[test]
fn list_descriptors_parses_asymmetric_ranges_and_redacts_debug() {
    let (server, _cookie, mut client) = start_client("desc-ok-token", RpcLimits::DEFAULT);
    let descs = client
        .list_descriptors("openfrost-watch")
        .expect("listdescriptors");
    assert_default_descriptors(&descs);
    assert!(!format!("{:?}", &descs[0]).contains("tpubExt"));

    let rec = server.state.lock().expect("state").recorded.clone();
    assert_eq!(rec[0].path, "/wallet/openfrost-watch");
    assert_eq!(rec[0].method, "listdescriptors");
    assert_eq!(rec[0].params, vec![Value::Bool(false)]);
}

#[test]
fn list_descriptors_handles_next_alias_exhausted_range_and_wallet_name_space() {
    let (server, _cookie, mut client) = start_client("desc-compat-token", RpcLimits::DEFAULT);
    let json = r#"{"wallet_name":"w","descriptors":[{"desc":"tr(a/0/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,999],"next":7},{"desc":"tr(b/0/*)#2","timestamp":2,"active":true,"internal":false,"range":[0,999],"next_index":1000},{"desc":"tr(c/0/*)#3","timestamp":3,"active":false,"range":[10,99],"next_index":10},{"desc":"addr(tb1pexample)#4","timestamp":4,"active":false}]}"#;
    set_override(&server, json.into());
    let descs = client.list_descriptors("w").expect("compat descriptors");
    assert_eq!(descs[0].next_index, Some(7));
    assert_eq!(descs[1].range, Some((0, 999)));
    assert_eq!(descs[1].next_index, Some(1000));
    assert_eq!(descs[2].range, Some((10, 99)));
    assert_eq!(descs[2].next_index, Some(10));
    assert_eq!(
        (descs[3].internal, descs[3].range, descs[3].next_index),
        (None, None, None)
    );
    let spaced = client.list_descriptors("watch one").expect("spaced wallet");
    assert_eq!(spaced.len(), 3);
}

fn malformed_desc_envelope_cases() -> Vec<&'static str> {
    vec![
        "[]",
        r#"{"wallet_name":"other","descriptors":[]}"#,
        r#"{"wallet_name":"w"}"#,
        r#"{"wallet_name":"w","descriptors":"bad"}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"","timestamp":1,"active":false}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x)#1","timestamp":"now","active":false}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x)#1","timestamp":1,"active":false,"internal":true}]}"#,
    ]
}

fn malformed_desc_required_field_cases() -> Vec<&'static str> {
    vec![
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"range":[0,99],"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":null,"range":[0,99],"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":null,"next_index":null}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,99]}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,99],"next_index":null}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"addr(x)#1","timestamp":1,"active":true,"internal":false}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":false}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":false,"range":[0,99]}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"addr(x)#1","timestamp":1,"active":false,"range":[0,99],"next_index":0}]}"#,
    ]
}

fn malformed_desc_range_cases() -> Vec<&'static str> {
    vec![
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0],"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,1,2],"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[10,5],"next_index":5}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,2147483648],"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"addr(x)#1","timestamp":1,"active":false,"next_index":0}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,99],"next":1,"next_index":2}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[10,20],"next_index":9}]}"#,
        r#"{"wallet_name":"w","descriptors":[{"desc":"tr(x/*)#1","timestamp":1,"active":true,"internal":false,"range":[0,999],"next_index":1001}]}"#,
    ]
}

#[test]
fn list_descriptors_rejects_invalid_target_and_malformed_responses() {
    let (server, _cookie, mut client) = start_client("desc-bad-token", RpcLimits::DEFAULT);
    assert!(matches!(
        client.list_descriptors(""),
        Err(CoreRpcError::InvalidTarget)
    ));
    assert!(server.state.lock().expect("state").recorded.is_empty());

    let cases = malformed_desc_envelope_cases()
        .into_iter()
        .chain(malformed_desc_required_field_cases())
        .chain(malformed_desc_range_cases());
    for body in cases {
        set_override(&server, body.into());
        let err = client.list_descriptors("w").expect_err("reject malformed");
        assert!(matches!(err, CoreRpcError::InvalidResponse));
    }
}

#[test]
fn list_descriptors_enforces_response_byte_and_value_caps() {
    let mut http_cap = RpcLimits::DEFAULT;
    http_cap.http.max_body_bytes = 512;
    let (server, _cookie, mut client) = start_client("desc-http-cap", http_cap);
    let pad = "a".repeat(600);
    set_override(
        &server,
        format!(
            r#"{{"wallet_name":"w","descriptors":[{{"desc":"{pad}","timestamp":1,"active":false}}]}}"#
        ),
    );
    assert!(matches!(
        client.list_descriptors("w"),
        Err(CoreRpcError::Http(_))
    ));

    let mut json_cap = RpcLimits::DEFAULT;
    json_cap.json.max_values = 10;
    let (_server2, _cookie2, mut client2) = start_client("desc-json-cap", json_cap);
    assert!(matches!(
        client2.list_descriptors("openfrost-watch"),
        Err(CoreRpcError::Json(_))
    ));
}
