//! Loopback TCP tests for typed `TxCategory` variants and `abandoned` flags.

#![forbid(unsafe_code)]

#[path = "loopback_mock/mod.rs"]
mod mock_bitcoind;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mock_bitcoind::handlers::{PRUNED_BLOCK_HASH, PRUNED_TXID, SAMPLE_RAW_TX, UNPRUNED_TXID};
use mock_bitcoind::MockBitcoind;
use ofw_core_rpc::{
    AuthSource, CoreRpcClient, CoreRpcError, RpcLimits, TcpConnector, TxCategory, Txid,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

const ORPHAN_TXID: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const IMMATURE_TXID: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const GENERATE_TXID: &str = "3333333333333333333333333333333333333333333333333333333333333333";

struct CookieFile {
    path: PathBuf,
}

impl CookieFile {
    fn write(contents: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ofw-core-rpc-tx-fields-{}-{id}.cookie",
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

fn all_categories_json() -> String {
    format!(
        "[{},{},{},{},{}]",
        format_args!(
            r#"{{"txid":"{UNPRUNED_TXID}","category":"send","amount":-0.01,"fee":-0.00001,"confirmations":0,"time":1700000001,"abandoned":true}}"#
        ),
        format_args!(
            r#"{{"txid":"{PRUNED_TXID}","category":"receive","amount":0.02,"confirmations":6,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800000,"time":1700000002}}"#
        ),
        format_args!(
            r#"{{"txid":"{GENERATE_TXID}","category":"generate","amount":3.125,"confirmations":101,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800001,"time":1700000003}}"#
        ),
        format_args!(
            r#"{{"txid":"{IMMATURE_TXID}","category":"immature","amount":3.125,"confirmations":100,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":800002,"time":1700000004}}"#
        ),
        format_args!(
            r#"{{"txid":"{ORPHAN_TXID}","category":"orphan","amount":3.125,"confirmations":0,"time":1700000005}}"#
        ),
    )
}

#[test]
fn list_transactions_parses_all_categories_and_abandoned_flag() {
    let (server, _cookie, mut client) = start_client("tx-cat-token", RpcLimits::DEFAULT);
    set_override(&server, all_categories_json());
    let entries = client.list_transactions("w", 10, 0).expect("entries");
    let rec = server.state.lock().expect("state").recorded.clone();
    assert_eq!(rec[0].path, "/wallet/w");
    assert_eq!(rec[0].method, "listtransactions");
    assert_eq!(rec[0].params.len(), 4);
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].category, TxCategory::Send);
    assert_eq!(entries[0].abandoned, Some(true));
    assert_eq!(entries[1].category, TxCategory::Receive);
    assert_eq!(entries[1].abandoned, None);
    assert_eq!(entries[2].category, TxCategory::Generate);
    assert_eq!(entries[3].category, TxCategory::Immature);
    assert_eq!(entries[4].category, TxCategory::Orphan);
    assert_eq!(TxCategory::Orphan.as_core_str(), "orphan");
    assert_eq!(TxCategory::Immature.to_string(), "immature");
    assert_eq!(TxCategory::Generate.to_string(), "generate");
}

#[test]
fn get_wallet_transaction_reads_abandoned_from_details_array() {
    let (server, _cookie, mut client) = start_client("get-tx-abandoned", RpcLimits::DEFAULT);
    let txid = Txid::from_hex(UNPRUNED_TXID).expect("txid");
    let abandoned_json = format!(
        r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.01,"fee":-0.00001,"confirmations":0,"details":[{{"category":"send","amount":-0.01,"abandoned":true}},{{"category":"receive","amount":0.005}}],"hex":"{SAMPLE_RAW_TX}"}}"#
    );
    set_override(&server, abandoned_json);
    let tx = client.get_wallet_transaction("w", txid).expect("abandoned");
    assert_eq!(tx.abandoned, Some(true));

    let live_json = format!(
        r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.01,"fee":-0.00001,"confirmations":0,"details":[{{"category":"send","amount":-0.01,"abandoned":false}}],"hex":"{SAMPLE_RAW_TX}"}}"#
    );
    set_override(&server, live_json);
    let live = client.get_wallet_transaction("w", txid).expect("live");
    assert_eq!(live.abandoned, Some(false));

    let no_flag_json = format!(
        r#"{{"txid":"{UNPRUNED_TXID}","amount":0.01,"confirmations":0,"details":[{{"category":"receive","amount":0.01}}],"hex":"{SAMPLE_RAW_TX}"}}"#
    );
    set_override(&server, no_flag_json);
    let recv = client.get_wallet_transaction("w", txid).expect("receive");
    assert_eq!(recv.abandoned, None);
}

fn bad_entry(txid: &str, cat: &str, confs: i64, extra: &str) -> String {
    format!(
        r#"[{{"txid":"{txid}","category":"{cat}","amount":0.1,"confirmations":{confs},"time":1{extra}}}]"#
    )
}

fn bad_category_cases() -> Vec<String> {
    let blk = format!(r#","blockhash":"{PRUNED_BLOCK_HASH}","blockheight":1"#);
    let ab = r#","abandoned":true"#;
    vec![
        bad_entry(ORPHAN_TXID, "move", 0, ""),
        bad_entry(ORPHAN_TXID, "", 0, ""),
        bad_entry(ORPHAN_TXID, "orphan", 1, &blk),
        bad_entry(IMMATURE_TXID, "immature", 0, ""),
        bad_entry(IMMATURE_TXID, "immature", 101, &blk),
        bad_entry(GENERATE_TXID, "generate", 100, &blk),
        bad_entry(UNPRUNED_TXID, "send", 0, r#","abandoned":"yes""#),
        bad_entry(UNPRUNED_TXID, "send", 1, &format!("{blk}{ab}")),
        bad_entry(UNPRUNED_TXID, "send", -2, ab),
    ]
}

#[test]
fn list_transactions_rejects_malformed_categories_and_abandoned_flags() {
    let (server, _cookie, mut client) = start_client("bad-cat-token", RpcLimits::DEFAULT);
    for body in bad_category_cases() {
        set_override(&server, body);
        let err = client.list_transactions("w", 10, 0).expect_err("reject");
        assert!(matches!(err, CoreRpcError::InvalidResponse));
    }
}

fn bad_get_tx_cases() -> Vec<String> {
    vec![
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":0,"details":"bad","hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":0,"details":[123],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":0,"details":[{{"abandoned":"yes"}}],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":0,"details":[{{"abandoned":true}},{{"abandoned":false}}],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":0,"abandoned":false,"details":[{{"abandoned":true}}],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":2,"blockhash":"{PRUNED_BLOCK_HASH}","blockheight":10,"details":[{{"abandoned":true}}],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
        format!(
            r#"{{"txid":"{UNPRUNED_TXID}","amount":-0.1,"confirmations":-1,"details":[{{"abandoned":true}}],"hex":"{SAMPLE_RAW_TX}"}}"#
        ),
    ]
}

#[test]
fn get_wallet_transaction_rejects_malformed_and_contradictory_abandoned() {
    let (server, _cookie, mut client) = start_client("bad-gettx-token", RpcLimits::DEFAULT);
    let txid = Txid::from_hex(UNPRUNED_TXID).expect("txid");
    for body in bad_get_tx_cases() {
        set_override(&server, body);
        let err = client
            .get_wallet_transaction("w", txid)
            .expect_err("reject");
        assert!(matches!(err, CoreRpcError::InvalidResponse));
    }
}

#[test]
fn tx_calls_enforce_response_byte_cap_over_loopback() {
    let mut limits = RpcLimits::DEFAULT;
    limits.http.max_body_bytes = 512;
    let (server, _cookie, mut client) = start_client("cap-tx-token", limits);
    let txid = Txid::from_hex(UNPRUNED_TXID).expect("txid");
    let big_label = "a".repeat(600);
    set_override(
        &server,
        format!(
            r#"[{{"txid":"{UNPRUNED_TXID}","category":"receive","amount":0.1,"confirmations":0,"time":1,"label":"{big_label}"}}]"#
        ),
    );
    assert!(matches!(
        client.list_transactions("w", 10, 0),
        Err(CoreRpcError::Http(_))
    ));
    let big_hex = "00".repeat(300);
    set_override(
        &server,
        format!(r#"{{"txid":"{UNPRUNED_TXID}","amount":0.1,"confirmations":0,"hex":"{big_hex}"}}"#),
    );
    assert!(matches!(
        client.get_wallet_transaction("w", txid),
        Err(CoreRpcError::Http(_))
    ));
}

fn assert_utxo_debug_redacts(server: &MockBitcoind, client: &mut CoreRpcClient<TcpConnector>) {
    let desc = "tr([01020304/86h/1h/0h]02abcdsecret)#1234abcd";
    set_override(
        server,
        format!(
            r#"[{{"txid":"{PRUNED_TXID}","vout":0,"address":"desc:","scriptPubKey":"512000","amount":0.1,"confirmations":1,"spendable":true,"solvable":true,"safe":true,"desc":"{desc}"}}]"#
        ),
    );
    let utxos = client.list_unspent("w", 0, 9_999_999).expect("utxo");
    assert!(!format!("{:?}", &utxos[0]).contains(desc));
    let mut other = utxos[0].clone();
    other.desc = Some("wpkh(other-secret-desc)#abcd1234".into());
    assert_eq!(format!("{:?}", &utxos[0]), format!("{other:?}"));
}

#[test]
fn debug_redacts_labels_and_descriptors_on_entries_since_block_and_utxos() {
    let (server, _cookie, mut client) = start_client("debug-redact-token", RpcLimits::DEFAULT);
    let label = "Payroll Alice";
    let tx_json = format!(
        r#"{{"txid":"{PRUNED_TXID}","category":"receive","address":"label:","amount":0.1,"confirmations":0,"time":1,"label":"{label}","abandoned":false}}"#
    );
    set_override(&server, format!("[{tx_json}]"));
    let entry = client.list_transactions("w", 10, 0).expect("entry");
    assert_eq!(entry[0].abandoned, Some(false));
    assert!(!format!("{:?}", &entry[0]).contains(label));
    let mut other_entry = entry[0].clone();
    other_entry.label = Some("Different Secret Label".into());
    assert_eq!(format!("{:?}", &entry[0]), format!("{other_entry:?}"));
    set_override(
        &server,
        format!(r#"{{"transactions":[{tx_json}],"removed":[],"lastblock":"{PRUNED_BLOCK_HASH}"}}"#),
    );
    let since = client.list_since_block("w", None, 1, true, true).unwrap();
    assert!(!format!("{since:?}").contains(label));
    assert_utxo_debug_redacts(&server, &mut client);
}
