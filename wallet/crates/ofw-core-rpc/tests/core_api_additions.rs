//! Regression tests for `get_block_hash`, RBF conflict metadata, and `wallet_delta_sats`.

#![forbid(unsafe_code)]

mod common;

use common::{http_reply, static_client};
use ofw_core_rpc::{
    BlockHash, ChainInfo, ChainNetwork, CoreRpcError, FeeMode, ImportDescriptor, ImportTimestamp,
    PrunePolicy, RpcLimits, Txid,
};

const ASYM_HASH: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
const REPL_TXID: &str = "1f1e1d1c1b1a191817161514131211100f0e0d0c0b0a09080706050403020100";
const CONF_TXID: &str = "fedcba98765432100123456789abcdeffedcba98765432100123456789abcdef";
const RAW_HEX: &str = "020000000100";

#[test]
fn get_block_hash_decodes_internal_byte_order_and_validates_height() {
    let ok = format!(r#"{{"result":"{ASYM_HASH}","error":null,"id":1}}"#);
    let bad = r#"{"result":123,"error":null,"id":2}"#;
    let (mut cli, cap) = static_client(
        vec![http_reply("200 OK", &ok), http_reply("200 OK", bad)],
        RpcLimits::DEFAULT,
    );
    let hash = cli.get_block_hash(800_000).unwrap();
    let expected: [u8; 32] = core::array::from_fn(|i| 31u8 - i as u8);
    assert_eq!(hash, BlockHash::from_internal_bytes(expected));
    assert_eq!(hash.as_internal_bytes(), &expected);
    assert!(matches!(
        cli.get_block_hash(800_001),
        Err(CoreRpcError::InvalidResponse)
    ));
    assert!(matches!(
        cli.get_block_hash(i32::MAX as u64 + 1),
        Err(CoreRpcError::InvalidTarget)
    ));
    let req1 = String::from_utf8(cap.lock().unwrap()[0].clone()).unwrap();
    assert!(req1.contains(r#""method":"getblockhash","params":[800000]"#));
}

#[test]
fn wallet_tx_raw_parses_rbf_conflicts_trusted_and_computes_wallet_delta() {
    let txid = Txid::from_hex(ASYM_HASH).unwrap();
    let repl = Txid::from_hex(REPL_TXID).unwrap();
    let conf = Txid::from_hex(CONF_TXID).unwrap();
    let body = format!(
        r#"{{"result":{{"txid":"{ASYM_HASH}","amount":-0.00100000,"fee":-0.00000500,"confirmations":0,"hex":"{RAW_HEX}","replaced_by_txid":"{REPL_TXID}","walletconflicts":["{REPL_TXID}","{CONF_TXID}","{REPL_TXID}"],"mempoolconflicts":["{CONF_TXID}","{CONF_TXID}"],"trusted":false}},"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
    let raw = cli.get_wallet_transaction("w", txid).unwrap();
    assert_eq!(raw.amount_sats, -100_000);
    assert_eq!(raw.fee_sats, Some(-500));
    assert_eq!(raw.wallet_delta_sats(), Some(-100_500));
    assert_eq!(raw.replaced_by_txid, Some(repl));
    assert_eq!(raw.wallet_conflicts, vec![repl, conf]);
    assert_eq!(raw.mempool_conflicts, vec![conf]);
    assert_eq!(raw.trusted, Some(false));
}

#[test]
fn list_transactions_parses_rbf_and_mempool_conflicts_deduplicated() {
    let repl = Txid::from_hex(REPL_TXID).unwrap();
    let conf = Txid::from_hex(CONF_TXID).unwrap();
    let ok = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"fee":-0.000005,"confirmations":0,"time":1700000000,"replaced_by_txid":"{REPL_TXID}","walletconflicts":["{REPL_TXID}","{REPL_TXID}"],"mempoolconflicts":["{CONF_TXID}"],"trusted":true}}],"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &ok)], RpcLimits::DEFAULT);
    let e = &cli.list_transactions("w", 10, 0).unwrap()[0];
    assert_eq!(e.replaced_by_txid, Some(repl));
    assert_eq!(e.wallet_conflicts, vec![repl]);
    assert_eq!(e.mempool_conflicts, vec![conf]);
    assert_eq!(e.trusted, Some(true));
}

#[test]
fn list_transactions_rejects_bad_conflict_types_and_count_plus_skip_overflow() {
    let bad_trusted = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"confirmations":0,"time":1700000000,"trusted":"yes"}}],"error":null,"id":1}}"#
    );
    let bad_conflicts = format!(
        r#"{{"result":[{{"txid":"{ASYM_HASH}","category":"send","amount":-0.001,"confirmations":0,"time":1700000000,"mempoolconflicts":["not-hex"]}}],"error":null,"id":2}}"#
    );
    let replies = vec![
        http_reply("200 OK", &bad_trusted),
        http_reply("200 OK", &bad_conflicts),
    ];
    let (mut cli, _) = static_client(replies, RpcLimits::DEFAULT);
    for _ in 0..2 {
        assert!(matches!(
            cli.list_transactions("w", 10, 0),
            Err(CoreRpcError::InvalidResponse)
        ));
    }
    assert!(matches!(
        cli.list_transactions("w", 2_000_000_000, 200_000_000),
        Err(CoreRpcError::InvalidTarget)
    ));
}

#[test]
fn estimate_smart_fee_rejects_contradictory_errors_or_out_of_range_blocks() {
    let both =
        r#"{"result":{"feerate":0.00010000,"errors":["bad"],"blocks":2},"error":null,"id":1}"#;
    let zero_blocks = r#"{"result":{"feerate":0.00010000,"blocks":0},"error":null,"id":2}"#;
    let high_blocks = r#"{"result":{"feerate":0.00010000,"blocks":1009},"error":null,"id":3}"#;
    let unavail_bad = r#"{"result":{"errors":["no data"],"blocks":0},"error":null,"id":4}"#;
    let (mut cli, _) = static_client(
        vec![
            http_reply("200 OK", both),
            http_reply("200 OK", zero_blocks),
            http_reply("200 OK", high_blocks),
            http_reply("200 OK", unavail_bad),
        ],
        RpcLimits::DEFAULT,
    );
    for _ in 0..4 {
        assert!(matches!(
            cli.estimate_smart_fee(2, FeeMode::Conservative),
            Err(CoreRpcError::InvalidResponse)
        ));
    }
}

#[test]
fn height_bounds_and_missing_stop_height_are_rejected() {
    let over = i32::MAX as u64 + 1;
    let bad_chain = format!(
        r#"{{"result":{{"chain":"signet","blocks":{over},"headers":0,"bestblockhash":"{ASYM_HASH}","initialblockdownload":false,"pruned":false}},"error":null,"id":1}}"#
    );
    let missing = r#"{"result":{"start_height":10},"error":null,"id":2}"#;
    let over_stop =
        format!(r#"{{"result":{{"start_height":10,"stop_height":{over}}},"error":null,"id":3}}"#);
    let replies = vec![
        http_reply("200 OK", &bad_chain),
        http_reply("200 OK", missing),
        http_reply("200 OK", &over_stop),
    ];
    let (mut cli, _) = static_client(replies, RpcLimits::DEFAULT);
    let t = cli.rescan_blockchain_to_tip("w", 10, over);
    assert!(matches!(t, Err(CoreRpcError::InvalidTarget)));
    let c = cli.get_blockchain_info(ChainNetwork::Signet);
    assert!(matches!(c, Err(CoreRpcError::InvalidResponse)));
    for _ in 0..2 {
        let r = cli.rescan_blockchain("w", 10);
        assert!(matches!(r, Err(CoreRpcError::InvalidResponse)));
    }
}

fn signet_chain() -> ChainInfo {
    ChainInfo {
        chain: ChainNetwork::Signet,
        blocks: 870_000,
        headers: Some(870_000),
        best_block_hash: BlockHash::from_hex(ASYM_HASH).unwrap(),
        initial_block_download: false,
        pruned: true,
        prune_height: Some(850_000),
    }
}

fn ranged_desc_with_large_next() -> ImportDescriptor {
    ImportDescriptor {
        desc: "tr([01020304/86h/1h/0h]tpubExample/0/*)#abcd1234".into(),
        active: true,
        internal: Some(false),
        range: None,
        next_index: Some(1_500),
        timestamp: ImportTimestamp::Now,
        label: None,
    }
}

fn uncertain_import_replies() -> [Vec<u8>; 4] {
    let abort = r#"{"result":null,"error":{"code":-1,"message":"Rescan aborted by user."},"id":1}"#;
    let rescan_fail = r#"{"result":[{"success":false,"error":{"code":-1,"message":"Failed to rescan before time 1700000000"}}],"error":null,"id":1}"#;
    let rescan_desc = r#"{"result":[{"success":false,"error":{"code":-1,"message":"Rescan failed for descriptor with timestamp 1700000000"}}],"error":null,"id":1}"#;
    let no_err = r#"{"result":[{"success":false}],"error":null,"id":1}"#;
    [
        http_reply("500 Internal Server Error", abort),
        http_reply("200 OK", rescan_fail),
        http_reply("200 OK", rescan_desc),
        http_reply("200 OK", no_err),
    ]
}

#[test]
fn later_uncertain_import_entry_overrides_first_definite_failure() {
    let chain = signet_chain();
    let descs = [ranged_desc_with_large_next(), ranged_desc_with_large_next()];
    let later_rescan = r#"{"result":[{"success":false,"error":{"code":-8,"message":"bad"}},{"success":false,"error":{"code":-1,"message":"Rescan failed for descriptor"}}],"error":null,"id":1}"#;
    let later_missing = r#"{"result":[{"success":false,"error":{"code":-8,"message":"bad"}},{"success":false}],"error":null,"id":1}"#;
    for body in [later_rescan, later_missing] {
        let (mut cli, _) = static_client(vec![http_reply("200 OK", body)], RpcLimits::DEFAULT);
        let err = cli
            .import_descriptors_and_rescan(
                "w",
                &descs,
                850_000,
                PrunePolicy::StrictBirthday,
                &chain,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            CoreRpcError::ImportStatusUncertain {
                start_height: 850_000,
                min_stop: 870_000,
                ..
            }
        ));
    }
}

#[test]
fn post_commit_import_rescan_aborts_and_missing_entry_errors_are_uncertain() {
    let chain = signet_chain();
    let descs = [ranged_desc_with_large_next()];
    for reply in uncertain_import_replies() {
        let (mut cli, _) = static_client(vec![reply], RpcLimits::DEFAULT);
        let err = cli
            .import_descriptors_and_rescan(
                "w",
                &descs,
                850_000,
                PrunePolicy::StrictBirthday,
                &chain,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            CoreRpcError::ImportStatusUncertain {
                start_height: 850_000,
                min_stop: 870_000,
                ..
            }
        ));
    }
}
