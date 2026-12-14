//! Regression tests for Bitcoin Core RPC parsing invariants, pre-flight checks and recovery.

#![forbid(unsafe_code)]

mod common;

use common::{http_reply, static_client, SAMPLE_HASH};
use ofw_core_rpc::{
    BlockHash, ChainInfo, ChainNetwork, CoreRpcError, ImportDescriptor, ImportTimestamp,
    PrunePolicy, RpcLimits, Txid,
};

const RAW_HEX: &str = "020000000100";

fn sample_desc() -> ImportDescriptor {
    ImportDescriptor {
        desc: "tr([01020304/86h/1h/0h]tpubExample/0/*)#abcd1234".into(),
        active: true,
        internal: Some(false),
        range: Some((0, 99)),
        next_index: Some(0),
        timestamp: ImportTimestamp::Now,
        label: None,
    }
}

fn signet_chain() -> ChainInfo {
    ChainInfo {
        chain: ChainNetwork::Signet,
        blocks: 870_000,
        headers: Some(870_000),
        best_block_hash: BlockHash::from_hex(SAMPLE_HASH).unwrap(),
        initial_block_download: false,
        pruned: true,
        prune_height: Some(850_000),
    }
}

#[test]
fn positive_wallet_relative_fee_is_accepted_on_mixed_ownership_txs() {
    let txid = Txid::from_hex(SAMPLE_HASH).unwrap();
    let get_body = format!(
        r#"{{"result":{{"txid":"{SAMPLE_HASH}","amount":-0.01,"fee":0.00010000,"confirmations":0,"hex":"{RAW_HEX}"}},"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &get_body)], RpcLimits::DEFAULT);
    assert_eq!(
        cli.get_wallet_transaction("w", txid).unwrap().fee_sats,
        Some(10_000)
    );
    let list_body = format!(
        r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"send","amount":-0.01,"fee":0.00010000,"confirmations":0,"time":1700000000}}],"error":null,"id":1}}"#
    );
    let (mut cli2, _) = static_client(vec![http_reply("200 OK", &list_body)], RpcLimits::DEFAULT);
    assert_eq!(
        cli2.list_transactions("w", 10, 0).unwrap()[0].fee_sats,
        Some(10_000)
    );
}

#[test]
fn get_raw_transaction_maps_exact_block_not_available_to_block_pruned() {
    let txid = Txid::from_hex(SAMPLE_HASH).unwrap();
    let block = BlockHash::from_hex(SAMPLE_HASH).unwrap();
    let body = r#"{"result":null,"error":{"code":-1,"message":"Block not available"},"id":1}"#;
    let (mut cli, _) = static_client(
        vec![http_reply("500 Internal Server Error", body)],
        RpcLimits::DEFAULT,
    );
    assert!(matches!(
        cli.get_raw_transaction(txid, Some(block)),
        Err(CoreRpcError::BlockPruned)
    ));
}

fn non_ranged_desc() -> ImportDescriptor {
    ImportDescriptor {
        desc: "addr(tb1qexample)#abcd1234".into(),
        active: false,
        internal: None,
        range: None,
        next_index: None,
        timestamp: ImportTimestamp::Now,
        label: None,
    }
}

fn invalid_import_samples() -> Vec<ImportDescriptor> {
    let ranged = |f: fn(&mut ImportDescriptor)| {
        let mut d = sample_desc();
        f(&mut d);
        d
    };
    let fixed = |f: fn(&mut ImportDescriptor)| {
        let mut d = non_ranged_desc();
        f(&mut d);
        d
    };
    vec![
        ranged(|d| d.range = Some((0, 1 << 31))),
        ranged(|d| d.range = Some((0, 1_000_000))),
        ranged(|d| d.next_index = Some(100)),
        ranged(|d| d.label = Some("lbl".into())),
        fixed(|d| {
            d.internal = Some(true);
            d.label = Some("lbl".into());
        }),
        fixed(|d| d.active = true),
        fixed(|d| d.range = Some((0, 10))),
        fixed(|d| d.next_index = Some(0)),
        fixed(|d| d.label = Some("*".into())),
    ]
}

#[test]
fn preflight_descriptor_validation_blocks_invalid_batches_before_rpc() {
    let chain = signet_chain();
    for bad in invalid_import_samples() {
        let descs = [sample_desc(), bad];
        let (mut cli, cap) = static_client(Vec::new(), RpcLimits::DEFAULT);
        let res = cli.import_descriptors_and_rescan(
            "w",
            &descs,
            850_000,
            PrunePolicy::StrictBirthday,
            &chain,
        );
        assert!(matches!(res, Err(CoreRpcError::InvalidTarget)));
        assert!(cap.lock().unwrap().is_empty());
    }
}

#[test]
fn post_dispatch_import_errors_return_import_status_uncertain() {
    let chain = signet_chain();
    let descs = [sample_desc()];
    let bad_replies = [
        http_reply("200 OK", r#"{"result":[],"error":null,"id":1}"#),
        http_reply(
            "200 OK",
            r#"{"result":[{"success":true,"error":{"code":-1,"message":"bad"}}],"error":null,"id":1}"#,
        ),
        http_reply(
            "200 OK",
            r#"{"result":[{"success":true}],"error":null,"id":99}"#,
        ),
    ];
    for reply in bad_replies {
        let (mut cli, _) = static_client(vec![reply], RpcLimits::DEFAULT);
        let err = cli
            .import_descriptors_and_rescan("w", &descs, 800_000, PrunePolicy::ClampToPruned, &chain)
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

fn rescan_reply(id: u64, stop: &str) -> Vec<u8> {
    let body = format!(
        r#"{{"result":{{"start_height":850000,"stop_height":{stop}}},"error":null,"id":{id}}}"#
    );
    http_reply("200 OK", &body)
}

#[test]
fn rescan_to_tip_enforces_min_stop_and_handles_null_stop_height() {
    let replies = vec![
        rescan_reply(1, "860000"),
        rescan_reply(2, "null"),
        rescan_reply(3, "870000"),
    ];
    let (mut cli, _) = static_client(replies, RpcLimits::DEFAULT);
    let r1 = cli.rescan_blockchain_to_tip("w", 850_000, 870_000);
    assert!(matches!(
        r1,
        Err(CoreRpcError::RescanIncomplete {
            start_height: 850_000,
            stop_height: Some(860_000)
        })
    ));
    let r2 = cli.rescan_blockchain_to_tip("w", 850_000, 870_000);
    assert!(matches!(
        r2,
        Err(CoreRpcError::RescanIncomplete {
            start_height: 850_000,
            stop_height: None
        })
    ));
    assert_eq!(
        cli.rescan_blockchain_to_tip("w", 850_000, 870_000).unwrap(),
        870_000
    );
}

#[test]
fn list_unspent_rejects_duplicate_outpoints_and_out_of_range_confirmations() {
    let dup = format!(
        r#"{{"result":[{{"txid":"{SAMPLE_HASH}","vout":0,"scriptPubKey":"512000","amount":0.01,"confirmations":6,"spendable":true,"solvable":true,"safe":true}},{{"txid":"{SAMPLE_HASH}","vout":0,"scriptPubKey":"512000","amount":0.01,"confirmations":6,"spendable":true,"solvable":true,"safe":true}}],"error":null,"id":1}}"#
    );
    let (mut c1, _) = static_client(vec![http_reply("200 OK", &dup)], RpcLimits::DEFAULT);
    assert!(matches!(
        c1.list_unspent("w", 1, 100),
        Err(CoreRpcError::InvalidResponse)
    ));
    let low_conf = format!(
        r#"{{"result":[{{"txid":"{SAMPLE_HASH}","vout":0,"scriptPubKey":"512000","amount":0.01,"confirmations":0,"spendable":true,"solvable":true,"safe":true}}],"error":null,"id":1}}"#
    );
    let (mut c2, _) = static_client(vec![http_reply("200 OK", &low_conf)], RpcLimits::DEFAULT);
    assert!(matches!(
        c2.list_unspent("w", 6, 100),
        Err(CoreRpcError::InvalidResponse)
    ));
    let high_conf = format!(
        r#"{{"result":[{{"txid":"{SAMPLE_HASH}","vout":0,"scriptPubKey":"512000","amount":0.01,"confirmations":101,"spendable":true,"solvable":true,"safe":true}}],"error":null,"id":1}}"#
    );
    let (mut c3, _) = static_client(vec![http_reply("200 OK", &high_conf)], RpcLimits::DEFAULT);
    assert!(matches!(
        c3.list_unspent("w", 1, 100),
        Err(CoreRpcError::InvalidResponse)
    ));
}

#[test]
fn chain_info_headers_minus_one_and_partial_import_display() {
    let ok = format!(
        r#"{{"result":{{"chain":"signet","blocks":0,"headers":-1,"bestblockhash":"{SAMPLE_HASH}","initialblockdownload":true,"pruned":false}},"error":null,"id":1}}"#
    );
    let bad = format!(
        r#"{{"result":{{"chain":"signet","blocks":0,"headers":-2,"bestblockhash":"{SAMPLE_HASH}","initialblockdownload":true,"pruned":false}},"error":null,"id":2}}"#
    );
    let replies = vec![http_reply("200 OK", &ok), http_reply("200 OK", &bad)];
    let (mut cli, _) = static_client(replies, RpcLimits::DEFAULT);
    assert_eq!(
        cli.get_blockchain_info(ChainNetwork::Signet)
            .unwrap()
            .headers,
        None
    );
    assert!(matches!(
        cli.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::InvalidResponse)
    ));
    let err = CoreRpcError::PartialImport {
        imported: 1,
        failed_index: 0,
        cause: Box::new(CoreRpcError::InvalidResponse),
    };
    assert!(err.to_string().contains("and entry 0 failed"), "got: {err}");
}
