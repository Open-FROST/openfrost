use super::{
    chain::with_headers,
    fixtures::*,
    forks::{branch, BRANCH, COMMON},
    prepare::pruned,
};
use crate::{convert, SyncError};
use ofw_wallet::{
    AnchorProvenance, Checkpoint, StoredTx, SyncUpdate, SyncWarning, WalletState,
    DIFFICULTY_INTERVAL, PRIOR_TIMES_LEN,
};

const MIB: usize = 1024 * 1024;
const POSITION: u64 = 2;

fn anchored(height: u64) -> Run {
    let genesis = Checkpoint::genesis(NET);
    let cp = Checkpoint::new(
        NET,
        DIFFICULTY_INTERVAL,
        hash(7),
        genesis.bits(),
        genesis.time(),
        [1; PRIOR_TIMES_LEN],
    )
    .unwrap();
    let mut w = WalletState::new(wallet().derivation().clone(), 1, cp).unwrap();
    let block = if height == cp.height() {
        cp.hash()
    } else {
        hash(1)
    };
    let tx = StoredTx::core_confirmed(received(1), height, block);
    w.apply_sync_update(SyncUpdate::core(w.tip(), vec![tx]))
        .unwrap();
    let mut c = super::mock::FaultCoreClient::new(cp.height() + 1, convert::rpc_hash(hash(9)));
    c.hashes.insert(cp.height(), convert::rpc_hash(cp.hash()));
    c.hashes.insert(height, convert::rpc_hash(block));
    Run::new(w, c)
}

fn proved() -> Run {
    let r = anchored(1);
    Run::new(with_proof(r.live, &received(1)), r.sync.backend)
}

// Encode a stage 1 record with its documented v1 proof status and index.
// Only this fixture supplies proof evidence. Core can never create it.
fn with_proof(w: WalletState, tx: &ofw_wallet::VerifiedTx) -> WalletState {
    const CORE: u8 = 2;
    const SPV: u8 = 3;
    let mut bytes = w.to_snapshot_bytes();
    let start = bytes
        .windows(tx.raw_bytes().len())
        .position(|b| b == tx.raw_bytes())
        .unwrap();
    let status = start + tx.raw_bytes().len();
    assert_eq!(bytes[status], CORE);
    bytes[status] = SPV;
    bytes.splice(status + 1..status + 1, POSITION.to_le_bytes());
    WalletState::from_snapshot_bytes(&bytes, NET).unwrap()
}

#[test]
fn c5_same_anchor_preserves_spv_position_and_witness() {
    let mut r = proved();
    let tx = payment(&[prev(1)], 100, own(), 50);
    r.sync.backend.add(&tx, Some((1, hash(1))));
    r.sync().unwrap();
    let record = &r.live.txs()[&tx.txid()];
    assert_eq!(
        record.anchor().unwrap().provenance,
        AnchorProvenance::SpvVerified { tx_index: POSITION }
    );
    assert_eq!(record.verified(), &received(1));
    roundtrip(&r.live);
}

#[test]
fn c5_refuses_changed_anchor_at_or_below_checkpoint() {
    for h in [1, DIFFICULTY_INTERVAL] {
        let mut r = anchored(h);
        r.sync.backend.hashes.insert(2, convert::rpc_hash(hash(2)));
        r.sync.backend.add(&received(1), Some((2, hash(2))));
        let before = r.store.0.clone();
        assert!(matches!(r.sync(), Err(SyncError::ReorgBelowCheckpoint)));
        r.unchanged(&before);
    }
}

#[test]
fn c5_refuses_omission_and_demotion() {
    for demote in [false, true] {
        let mut r = proved();
        if demote {
            r.sync.backend.add(&received(1), None);
        }
        let before = r.store.0.clone();
        assert!(matches!(
            r.sync(),
            Err(SyncError::ReorgBelowCheckpoint | SyncError::BackendFailed(_))
        ));
        r.unchanged(&before);
    }
}

#[test]
fn c5_oversize_confirmations_leave_wallet_and_store_intact() {
    const PADDING: usize = 7 * MIB / 2;
    let mut r = Run::new(wallet(), client(9));
    for n in 1..=5 {
        let tx = payment(&[prev(n)], 100, own(), PADDING);
        r.sync.backend.add(&tx, Some((n.into(), hash(n))));
    }
    let before = r.store.0.clone();
    assert!(matches!(r.sync(), Err(SyncError::SnapshotFull)));
    r.unchanged(&before);
    assert!(r.sync.session.raw_cache.is_empty());
}

#[test]
fn c5_eviction_leaves_no_cached_dust() {
    let mut r = Run::new(wallet(), client(9));
    let dust = payment(&[prev(1)], 1, own(), 3 * MIB);
    r.sync.backend.add(&dust, None);
    assert_eq!(
        r.sync().unwrap().warnings,
        [SyncWarning::EvictedUntrusted { count: 1 }]
    );
    assert!(r.sync.session.raw_cache.is_empty());
    roundtrip(&r.live);
}

#[test]
fn c2_c5_post_rescan_fault_keeps_birthday_pending() {
    let mut r = pruned();
    let before = r.store.0.clone();
    r.sync.backend.entries.clear();
    r.sync.backend.add(&received(1), None);
    r.sync.backend.raw.clear();
    assert!(matches!(r.sync(), Err(SyncError::BackendFailed(_))));
    assert_eq!(r.sync.session.pending_clamped_from, Some(1));
    r.unchanged(&before);
    r.sync.backend.entries.clear();
    assert_eq!(
        r.sync().unwrap().warnings,
        [SyncWarning::ClampedFromBirthday { birthday_height: 1 }]
    );
    assert!(r.sync().unwrap().warnings.is_empty());
}

#[test]
#[ignore = "Needs the Electrum adapter to verify a new proof on the return leg"]
fn i3_electrum_core_electrum_after_compaction() {
    // The Core leg uses an authenticated snapshot until an Electrum session can supply both legs.
    let mut r = proved();
    r.sync.backend.add(&received(1), Some((1, hash(1))));
    r.sync().unwrap();
    let restored = WalletState::from_snapshot_bytes(&r.store.0, NET).unwrap();
    let anchor = restored.txs()[&received(1).txid()].anchor().unwrap();
    assert_eq!(
        anchor.provenance,
        AnchorProvenance::SpvVerified { tx_index: POSITION }
    );
}

fn labeled_wallet() -> WalletState {
    use ofw_wallet::{Bip329Type, LabelStore, MAX_LABEL_BYTES};
    let mut w = super::chain::with_headers(DIFFICULTY_INTERVAL);
    let mut labels = LabelStore::new(NET);
    let text = "a".repeat(MAX_LABEL_BYTES);
    for n in 1..=11 * MIB / MAX_LABEL_BYTES {
        labels
            .set_label(Bip329Type::Tx, &prev(n as u8).txid.to_string(), None, &text)
            .unwrap();
    }
    w.replace_labels(labels).unwrap();
    w
}

#[test]
fn c5_labels_and_confirmations_are_sized_after_header_reset() {
    const TOO_LARGE: usize = 3 * MIB;
    const FITS_AFTER_RESET: usize = 79 * MIB / 32;
    const HEADER_BYTES: usize = 80;
    let mut r = Run::new(labeled_wallet(), client(1));
    let before = r.store.0.clone();
    for padding in [TOO_LARGE, FITS_AFTER_RESET] {
        let mut c =
            super::mock::FaultCoreClient::new(r.live.tip().0 + 1, convert::rpc_hash(hash(9)));
        c.follow_headers(&r.live);
        for n in [1, 2] {
            let tx = payment(&[prev(n)], 100, own(), padding);
            c.add(&tx, Some(r.live.tip()));
        }
        r.sync.backend = c;
        if padding == TOO_LARGE {
            assert!(matches!(r.sync(), Err(SyncError::SnapshotFull)));
            r.unchanged(&before);
        } else {
            r.sync().unwrap();
            let suffix = HEADER_BYTES * DIFFICULTY_INTERVAL as usize;
            assert!(r.store.0.len() + suffix > ofw_wallet::MAX_SNAPSHOT_BYTES);
            roundtrip(&r.live);
        }
    }
}

fn proven_wallet() -> WalletState {
    let headers = with_headers(4).header_chain().clone();
    let mut w = wallet();
    let anchors =
        [1, 3].map(|h| StoredTx::core_confirmed(received(h as u8), h, headers.hash_at(h).unwrap()));
    w.apply_sync_update(SyncUpdate::core(headers.tip(), anchors.into()))
        .unwrap();
    w.apply_sync_update(SyncUpdate::headers(headers, 1, vec![]))
        .unwrap();
    with_proof(with_proof(w, &received(1)), &received(3))
}

#[test]
fn c5_fork_keeps_only_shared_spv_positions() {
    let w = proven_wallet();
    let mut c = branch(5);
    for h in 1..=COMMON.into() {
        let block = w.header_chain().hash_at(h).unwrap();
        c.hashes.insert(h, convert::rpc_hash(block));
    }
    let kept = w.txs()[&received(1).txid()].clone();
    assert!(matches!(
        kept.anchor().unwrap().provenance,
        AnchorProvenance::SpvVerified { .. }
    ));
    c.add(
        kept.verified(),
        Some((1, kept.anchor().unwrap().block_hash)),
    );
    c.add(&received(3), Some((3, hash(BRANCH + 3))));
    let mut r = Run::new(w, c);
    r.sync().unwrap();
    r.sync.backend.hash_calls.sort_unstable();
    assert_eq!(r.sync.backend.hash_calls, [0, 1, 2, 3, 4]);
    assert_eq!(r.live.txs()[&received(1).txid()], kept);
    assert_eq!(
        r.live.txs()[&received(3).txid()],
        StoredTx::core_confirmed(received(3), 3, hash(BRANCH + 3))
    );
    assert_eq!(r.live.header_chain().tip().0, 0);
    roundtrip(&r.live);
}
