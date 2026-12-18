//! Loopback TCP integration tests for pruned Bitcoin Core watch-only wallet flows.

#![forbid(unsafe_code)]

#[path = "loopback_mock/mod.rs"]
mod mock_bitcoind;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mock_bitcoind::handlers::{
    BROADCAST_TXID, PRUNED_BLOCK_HASH, PRUNED_TXID, SAMPLE_RAW_TX, UNPRUNED_BLOCK_HASH,
    UNPRUNED_TXID,
};
use mock_bitcoind::MockBitcoind;
use ofw_codec::hex;
use ofw_core_rpc::{
    AuthSource, BlockHash, ChainNetwork, CoreRpcClient, CoreRpcError, FeeEstimate, FeeMode,
    ImportDescriptor, ImportTimestamp, PrunePolicy, RpcLimits, ScanStart, TcpConnector, Txid,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct CookieFile {
    path: PathBuf,
}

impl CookieFile {
    fn write(contents: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ofw-core-rpc-loopback-{}-{id}.cookie",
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

fn connect_client(server: &MockBitcoind, cookie: &CookieFile) -> CoreRpcClient<TcpConnector> {
    let connector = TcpConnector::new(server.addr, Duration::from_secs(2), Duration::from_secs(2))
        .expect("valid connector");
    CoreRpcClient::new(
        connector,
        server.addr.to_string(),
        AuthSource::CookieFile(cookie.path.clone()),
        RpcLimits::DEFAULT,
    )
    .expect("valid client")
}

fn sample_descriptor() -> ImportDescriptor {
    ImportDescriptor {
        desc: "tr([01020304/86h/1h/0h]tpubExample/0/*)#abcd1234".into(),
        active: true,
        internal: Some(false),
        range: Some((0, 999)),
        next_index: Some(0),
        timestamp: ImportTimestamp::Unix(1_600_000_000),
        label: None,
    }
}

fn start_client(token: &str) -> (MockBitcoind, CookieFile, CoreRpcClient<TcpConnector>) {
    let cookie = CookieFile::write(&format!("__cookie__:{token}\n"));
    let server = MockBitcoind::start(&format!("__cookie__:{token}"));
    let client = connect_client(&server, &cookie);
    (server, cookie, client)
}

#[test]
fn pruned_node_strict_birthday_refuses_before_importing() {
    let (server, _cookie, mut client) = start_client("loopback-secret-hex-0123456789");
    let chain = client
        .get_blockchain_info(ChainNetwork::Signet)
        .expect("chain");
    assert!(chain.pruned);
    assert_eq!(chain.prune_height, Some(850_000));
    client
        .ensure_watch_wallet("openfrost-watch")
        .expect("watch");

    let descs = [sample_descriptor()];
    let policy = PrunePolicy::StrictBirthday;
    let err = client
        .import_descriptors_and_rescan("openfrost-watch", &descs, 800_000, policy, &chain)
        .expect_err("strict birthday refuses pruned node");
    let expected = matches!(
        err,
        CoreRpcError::PrunedBelowBirthday {
            birthday_height: 800_000,
            prune_height: 850_000
        }
    );
    assert!(expected);
    let recorded = &server.state.lock().expect("state").recorded;
    assert!(!recorded.iter().any(|r| r.method == "importdescriptors"));
}

#[test]
fn pruned_node_clamp_imports_with_now_and_rescans_exact_prune_height() {
    let (server, _cookie, mut client) = start_client("loopback-clamp-token");
    let chain = client
        .get_blockchain_info(ChainNetwork::Signet)
        .expect("chain");
    client
        .ensure_watch_wallet("openfrost-watch")
        .expect("watch");
    let descs = [sample_descriptor()];
    let policy = PrunePolicy::ClampToPruned;
    let scan = client
        .import_descriptors_and_rescan("openfrost-watch", &descs, 800_000, policy, &chain)
        .expect("clamp succeeds");
    let expected_scan = ScanStart {
        start_height: 850_000,
        stop_height: 870_000,
        clamped_from: Some(800_000),
    };
    assert_eq!(scan, expected_scan);

    let recorded = &server.state.lock().expect("state").recorded;
    let methods: Vec<&str> = recorded.iter().map(|r| r.method.as_str()).collect();
    assert!(methods.ends_with(&["importdescriptors", "rescanblockchain"]));
    let rescan = recorded.last().expect("rescan call");
    assert_eq!(rescan.path, "/wallet/openfrost-watch");
    assert_eq!(rescan.params.len(), 1);
    assert_eq!(rescan.params[0].to_string(), "850000");
}

#[test]
fn pruned_block_raw_tx_fails_while_wallet_tx_succeeds() {
    let cookie = CookieFile::write("__cookie__:tx-secret-token\n");
    let server = MockBitcoind::start("__cookie__:tx-secret-token");
    let mut client = connect_client(&server, &cookie);

    let pruned_txid = Txid::from_hex(PRUNED_TXID).expect("txid");
    let pruned_block = BlockHash::from_hex(PRUNED_BLOCK_HASH).expect("block");
    let unpruned_txid = Txid::from_hex(UNPRUNED_TXID).expect("txid");
    let unpruned_block = BlockHash::from_hex(UNPRUNED_BLOCK_HASH).expect("block");

    let raw_err = client
        .get_raw_transaction(pruned_txid, Some(pruned_block))
        .expect_err("pruned block fails");
    assert!(matches!(raw_err, CoreRpcError::BlockPruned));

    let wallet_tx = client
        .get_wallet_transaction("openfrost-watch", pruned_txid)
        .expect("wallet DB still serves raw tx bytes");
    assert_eq!(wallet_tx.txid, pruned_txid);
    assert_eq!(wallet_tx.amount_sats, 1_500_000);
    assert_eq!(wallet_tx.fee_sats, Some(-250));
    assert_eq!(wallet_tx.raw_tx, hex::decode(SAMPLE_RAW_TX).expect("hex"));

    let unpruned_raw = client
        .get_raw_transaction(unpruned_txid, Some(unpruned_block))
        .expect("unpruned raw tx succeeds");
    assert_eq!(unpruned_raw, hex::decode(SAMPLE_RAW_TX).expect("hex"));
}

#[test]
fn list_unspent_and_list_transactions_check_overflow_and_negative_confirmations() {
    let cookie = CookieFile::write("__cookie__:utxo-secret-token\n");
    let server = MockBitcoind::start("__cookie__:utxo-secret-token");
    let mut client = connect_client(&server, &cookie);

    let utxos = client
        .list_unspent("openfrost-watch", 0, 9_999_999)
        .expect("valid UTXO list");
    assert_eq!(utxos.len(), 1);
    assert_eq!(utxos[0].amount_sats, 29_000_000);
    assert!(utxos[0].spendable);

    server.state.lock().expect("state").overflow_utxos = true;
    let overflow = client
        .list_unspent("openfrost-watch", 0, 9_999_999)
        .expect_err("cumulative MAX_MONEY overflow refused");
    assert!(matches!(overflow, CoreRpcError::AmountOverflow));

    let txs = client
        .list_transactions("openfrost-watch", 20, 0)
        .expect("transactions parse");
    assert_eq!(txs.len(), 2);
    assert_eq!(txs[0].amount_sats, 29_000_000);
    assert_eq!(txs[0].confirmations, 70_001);
    assert_eq!(txs[1].amount_sats, -500_000);
    assert_eq!(txs[1].fee_sats, Some(-1_234));
    assert_eq!(txs[1].confirmations, -2);
}

#[test]
fn fee_estimation_handles_unavailable_scientific_and_decimal_rates() {
    let (_server, _cookie, mut client) = start_client("fee-secret-token");
    let unavail = client.estimate_smart_fee(1, FeeMode::Conservative).unwrap();
    assert_eq!(unavail, FeeEstimate::Unavailable);

    let sci = client.estimate_smart_fee(2, FeeMode::Economical).unwrap();
    assert_eq!(
        sci,
        FeeEstimate::Rate {
            sat_per_kvb: 1_000,
            blocks: 2
        }
    );

    let dec = client.estimate_smart_fee(6, FeeMode::Conservative).unwrap();
    assert_eq!(
        dec,
        FeeEstimate::Rate {
            sat_per_kvb: 25_310,
            blocks: 6
        }
    );

    let bad = client.estimate_smart_fee(0, FeeMode::Conservative);
    assert!(matches!(bad, Err(CoreRpcError::InvalidTarget)));
}

#[test]
fn send_raw_transaction_broadcasts_bytes_and_refuses_empty_payload() {
    let cookie = CookieFile::write("__cookie__:broadcast-secret-token\n");
    let server = MockBitcoind::start("__cookie__:broadcast-secret-token");
    let mut client = connect_client(&server, &cookie);

    assert!(matches!(
        client.send_raw_transaction(&[]),
        Err(CoreRpcError::InvalidTarget)
    ));
    let raw = hex::decode(SAMPLE_RAW_TX).expect("hex");
    let txid = client.send_raw_transaction(&raw).expect("broadcast works");
    assert_eq!(txid.to_hex(), BROADCAST_TXID);
}
