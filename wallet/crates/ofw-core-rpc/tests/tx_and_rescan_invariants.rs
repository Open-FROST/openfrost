//! Integration tests for tx confirmation/fee invariants and pruned-rescan bounds and recovery.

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

fn signet_chain(blocks: u64, prune_height: u64) -> ChainInfo {
    ChainInfo {
        chain: ChainNetwork::Signet,
        blocks,
        headers: blocks,
        best_block_hash: BlockHash::from_hex(SAMPLE_HASH).expect("hash"),
        initial_block_download: false,
        pruned: true,
        prune_height: Some(prune_height),
    }
}

#[test]
fn tx_entry_rejects_contradictory_confirmations_and_blocks() {
    let cases = [
        format!(
            r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"send","amount":-0.01,"confirmations":-2,"blockhash":"{SAMPLE_HASH}","blockheight":850000,"time":1700000000}}],"error":null,"id":1}}"#
        ),
        format!(
            r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"receive","amount":0.01,"confirmations":0,"blockhash":"{SAMPLE_HASH}","blockheight":850000,"time":1700000000}}],"error":null,"id":1}}"#
        ),
        format!(
            r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"receive","amount":0.01,"confirmations":6,"blockheight":850000,"time":1700000000}}],"error":null,"id":1}}"#
        ),
        format!(
            r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"receive","amount":0.01,"confirmations":6,"blockhash":"{SAMPLE_HASH}","time":1700000000}}],"error":null,"id":1}}"#
        ),
    ];
    for body in cases {
        let (mut cli, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
        assert!(matches!(
            cli.list_transactions("w", 10, 0),
            Err(CoreRpcError::InvalidResponse)
        ));
    }
}

#[test]
fn wallet_tx_rejects_contradictory_confirmations_and_positive_fee() {
    let txid = Txid::from_hex(SAMPLE_HASH).expect("txid");
    let bad_cases = [
        format!(
            r#"{{"result":{{"txid":"{SAMPLE_HASH}","amount":0.01,"confirmations":-1,"blockhash":"{SAMPLE_HASH}","blockheight":850000,"hex":"{RAW_HEX}"}},"error":null,"id":1}}"#
        ),
        format!(
            r#"{{"result":{{"txid":"{SAMPLE_HASH}","amount":-0.01,"fee":0.00010000,"confirmations":0,"hex":"{RAW_HEX}"}},"error":null,"id":1}}"#
        ),
    ];
    for body in bad_cases {
        let (mut cli, _) = static_client(vec![http_reply("200 OK", &body)], RpcLimits::DEFAULT);
        assert!(matches!(
            cli.get_wallet_transaction("w", txid),
            Err(CoreRpcError::InvalidResponse)
        ));
    }
    let zero_fee = format!(
        r#"{{"result":{{"txid":"{SAMPLE_HASH}","amount":-0.01,"fee":0.00000000,"confirmations":0,"hex":"{RAW_HEX}"}},"error":null,"id":1}}"#
    );
    let (mut ok_cli, _) = static_client(vec![http_reply("200 OK", &zero_fee)], RpcLimits::DEFAULT);
    assert_eq!(
        ok_cli.get_wallet_transaction("w", txid).unwrap().fee_sats,
        Some(0)
    );
}

#[test]
fn tx_entry_rejects_positive_fee() {
    let pos_entry = format!(
        r#"{{"result":[{{"txid":"{SAMPLE_HASH}","category":"send","amount":-0.01,"fee":0.00010000,"confirmations":0,"time":1700000000}}],"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &pos_entry)], RpcLimits::DEFAULT);
    assert!(matches!(
        cli.list_transactions("w", 10, 0),
        Err(CoreRpcError::InvalidResponse)
    ));
}

#[test]
fn chain_info_rejects_prune_height_above_tip() {
    let bad_prune = format!(
        r#"{{"result":{{"chain":"signet","blocks":850000,"headers":850000,"bestblockhash":"{SAMPLE_HASH}","initialblockdownload":false,"pruned":true,"pruneheight":850001}},"error":null,"id":1}}"#
    );
    let (mut cli, _) = static_client(vec![http_reply("200 OK", &bad_prune)], RpcLimits::DEFAULT);
    assert!(matches!(
        cli.get_blockchain_info(ChainNetwork::Signet),
        Err(CoreRpcError::InvalidResponse)
    ));
}

#[test]
fn import_rejects_start_or_prune_height_above_tip_before_mutating_core() {
    let descs = [sample_desc()];
    let (mut c1, cap1) = static_client(Vec::new(), RpcLimits::DEFAULT);
    let ok_chain = signet_chain(870_000, 850_000);
    let err1 = c1.import_descriptors_and_rescan(
        "w",
        &descs,
        870_001,
        PrunePolicy::StrictBirthday,
        &ok_chain,
    );
    assert!(matches!(err1, Err(CoreRpcError::InvalidTarget)));
    assert!(cap1.lock().expect("cap").is_empty());

    let (mut c2, cap2) = static_client(Vec::new(), RpcLimits::DEFAULT);
    let bad_chain = signet_chain(870_000, 870_001);
    let err2 = c2.import_descriptors_and_rescan(
        "w",
        &descs,
        800_000,
        PrunePolicy::ClampToPruned,
        &bad_chain,
    );
    assert!(matches!(err2, Err(CoreRpcError::InvalidResponse)));
    assert!(cap2.lock().expect("cap").is_empty());
}

#[test]
fn post_import_rescan_failure_maps_code_minus4_and_recovers() {
    let ok_import = http_reply(
        "200 OK",
        r#"{"result":[{"success":true}],"error":null,"id":1}"#,
    );
    let pruned_err = http_reply(
        "500 Internal Server Error",
        r#"{"result":null,"error":{"code":-4,"message":"Can't rescan beyond pruned data"},"id":2}"#,
    );
    let ok_rescan = http_reply(
        "200 OK",
        r#"{"result":{"start_height":850000,"stop_height":870000},"error":null,"id":3}"#,
    );
    let (mut cli, _) = static_client(vec![ok_import, pruned_err, ok_rescan], RpcLimits::DEFAULT);
    let descs = [sample_desc()];
    let chain = signet_chain(870_000, 850_000);
    let err = cli
        .import_descriptors_and_rescan("w", &descs, 800_000, PrunePolicy::ClampToPruned, &chain)
        .expect_err("post-import rescan failure surfaces distinctly");
    let CoreRpcError::RescanFailedAfterImport {
        start_height,
        cause,
    } = err
    else {
        panic!("expected RescanFailedAfterImport, got {err:?}");
    };
    assert_eq!(start_height, 850_000);
    assert!(matches!(*cause, CoreRpcError::BlockPruned));
    assert_eq!(cli.rescan_blockchain("w", 850_000).unwrap(), 870_000);
}

#[test]
fn aborted_rescan_stopping_below_chain_tip_returns_rescan_failed_after_import() {
    let ok_import = http_reply(
        "200 OK",
        r#"{"result":[{"success":true}],"error":null,"id":1}"#,
    );
    let short_rescan = http_reply(
        "200 OK",
        r#"{"result":{"start_height":850000,"stop_height":860000},"error":null,"id":2}"#,
    );
    let (mut cli, _) = static_client(vec![ok_import, short_rescan], RpcLimits::DEFAULT);
    let descs = [sample_desc()];
    let chain = signet_chain(870_000, 850_000);
    let err = cli
        .import_descriptors_and_rescan("w", &descs, 800_000, PrunePolicy::ClampToPruned, &chain)
        .expect_err("aborted rescan below chain.blocks must fail");
    let CoreRpcError::RescanFailedAfterImport {
        start_height,
        cause,
    } = err
    else {
        panic!("expected RescanFailedAfterImport, got {err:?}");
    };
    assert_eq!(start_height, 850_000);
    assert!(matches!(*cause, CoreRpcError::InvalidResponse));
}

#[test]
fn rescan_reaching_or_exceeding_tip_succeeds_even_during_ibd() {
    let ok_import = http_reply(
        "200 OK",
        r#"{"result":[{"success":true}],"error":null,"id":1}"#,
    );
    let advanced_rescan = http_reply(
        "200 OK",
        r#"{"result":{"start_height":850000,"stop_height":870002},"error":null,"id":2}"#,
    );
    let (mut cli, _) = static_client(vec![ok_import, advanced_rescan], RpcLimits::DEFAULT);
    let descs = [sample_desc()];
    let mut chain = signet_chain(870_000, 850_000);
    chain.initial_block_download = true;
    let scan = cli
        .import_descriptors_and_rescan("w", &descs, 800_000, PrunePolicy::ClampToPruned, &chain)
        .expect("rescan past tip during regtest/IBD succeeds");
    assert_eq!(scan.start_height, 850_000);
    assert_eq!(scan.stop_height, 870_002);
    assert_eq!(scan.clamped_from, Some(800_000));
}

#[test]
fn partial_import_failure_surfaces_partial_import() {
    let partial = http_reply(
        "200 OK",
        r#"{"result":[{"success":true},{"success":false,"error":{"code":-5,"message":"bad desc"}}],"error":null,"id":1}"#,
    );
    let (mut cli, _) = static_client(vec![partial], RpcLimits::DEFAULT);
    let descs = [sample_desc(), sample_desc()];
    let chain = signet_chain(870_000, 850_000);
    let err = cli
        .import_descriptors_and_rescan("w", &descs, 850_000, PrunePolicy::StrictBirthday, &chain)
        .expect_err("partial import surfaces distinctly");
    let CoreRpcError::PartialImport {
        imported,
        failed_index,
        cause,
    } = err
    else {
        panic!("expected PartialImport, got {err:?}");
    };
    assert_eq!((imported, failed_index), (1, 1));
    assert!(matches!(*cause, CoreRpcError::Rpc { code: -5, .. }));
}

#[test]
fn total_import_failure_returns_plain_rpc_error() {
    let fail = http_reply(
        "200 OK",
        r#"{"result":[{"success":false,"error":{"code":-5,"message":"bad desc"}}],"error":null,"id":1}"#,
    );
    let (mut cli, _) = static_client(vec![fail], RpcLimits::DEFAULT);
    let descs = [sample_desc()];
    let chain = signet_chain(870_000, 850_000);
    let err = cli
        .import_descriptors_and_rescan("w", &descs, 850_000, PrunePolicy::StrictBirthday, &chain)
        .expect_err("total failure returns plain Rpc error");
    assert!(matches!(err, CoreRpcError::Rpc { code: -5, .. }));
}
