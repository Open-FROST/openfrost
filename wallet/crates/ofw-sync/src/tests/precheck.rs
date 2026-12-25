use super::fixtures::*;
use crate::{convert, CoreLimits, SyncError};
use ofw_core_rpc::CoreRpcError;
use ofw_wallet::{StoredTx, SyncUpdate};

fn funded() -> Run {
    let mut w = wallet();
    let entry = StoredTx::core_confirmed(received(1), 2, hash(2));
    w.apply_sync_update(SyncUpdate::core((3, hash(3)), vec![entry]))
        .unwrap();
    Run::new(w, client(4))
}

#[test]
fn c1_ibd_keeps_anchors() {
    let mut r = funded();
    let before = r.store.0.clone();
    r.sync.backend.info.initial_block_download = true;
    assert!(matches!(r.sync(), Err(SyncError::BackendFailed(_))));
    r.unchanged(&before);
}

#[test]
fn c1_lagging_node_keeps_anchors() {
    let mut r = funded();
    let before = r.store.0.clone();
    r.sync.backend = client(2);
    assert!(matches!(r.sync(), Err(SyncError::InsufficientChainWork)));
    r.unchanged(&before);
}

#[test]
fn c1_checks_checkpoint_even_above_wallet_tip() {
    let mut r = funded();
    let before = r.store.0.clone();
    r.sync.backend.hashes.insert(0, convert::rpc_hash(hash(5)));
    assert!(matches!(r.sync(), Err(SyncError::ReorgBelowCheckpoint)));
    r.unchanged(&before);
}

#[test]
fn c1_refuses_height_overflow() {
    let mut r = funded();
    let before = r.store.0.clone();
    r.sync.backend.info.blocks = u64::MAX;
    assert!(matches!(r.sync(), Err(SyncError::BackendFailed(_))));
    r.unchanged(&before);
}

#[test]
fn c1_counts_calls_before_dispatch() {
    let mut r = funded();
    let limits = CoreLimits {
        max_rpc_calls_per_sync: 1,
        ..Default::default()
    };
    assert!(matches!(
        r.sync.sync(&mut r.live, &mut r.store, &limits),
        Err(SyncError::SyncIncomplete)
    ));
    assert_eq!(r.sync.backend.calls, ["rpc.getblockchaininfo"]);
}

#[test]
fn c1_redacts_nested_rpc_errors() {
    let e = SyncError::from(CoreRpcError::PartialImport {
        imported: 1,
        failed_index: 1,
        cause: Box::new(CoreRpcError::rpc(-1, "descriptor label password")),
    });
    assert_eq!(format!("{e:?}"), "PartialImport");
    assert!(!e.to_string().contains("descriptor label password"));
}
