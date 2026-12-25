use super::fixtures::*;
use crate::{convert, CoreLimits, SyncError};
use bitcoin::Txid;
use ofw_wallet::{VerifiedTx, WalletError};
use std::collections::BTreeMap;

fn scan(r: &mut Run, limits: CoreLimits) -> Result<BTreeMap<Txid, VerifiedTx>, SyncError> {
    r.sync.session.bind(&r.live);
    let mut calls = crate::Calls::new(&mut r.sync.backend, &r.live, limits);
    let result = calls.scan(&mut r.sync.session, &r.live)?;
    Ok(result
        .transactions
        .into_iter()
        .map(|(id, tx)| (id, tx.verified))
        .collect())
}

#[test]
fn c3_moving_tip_exhausts_two_attempts() {
    let mut r = Run::new(wallet(), client(3));
    r.sync
        .backend
        .tips
        .extend([3, 4, 4, 5].map(|n| client(n).info));
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::SyncIncomplete)
    ));
    assert_eq!(
        r.sync
            .backend
            .calls
            .iter()
            .filter(|&&s| s == "rpc.listsinceblock")
            .count(),
        2
    );
}

#[test]
fn c3_confirmations_match_tip_and_block() {
    let mut r = Run::new(wallet(), client(6));
    let id = r.sync.backend.add(&received(1), Some((5, hash(5))));
    r.sync.backend.raw.get_mut(&id).unwrap().confirmations = 1;
    r.sync.backend.entries[0].confirmations = 1;
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::BackendFailed(_))
    ));
}

#[test]
fn c3_rejects_two_hashes_at_one_height() {
    let mut r = Run::new(wallet(), client(6));
    for n in [1, 2] {
        r.sync.backend.add(&received(n), Some((5, hash(n))));
    }
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::BackendFailed(_))
    ));
}

#[test]
fn c3_bytes_are_cumulative_across_attempts() {
    let mut r = Run::new(wallet(), client(3));
    let tx = received(1);
    r.sync.backend.add(&tx, None);
    r.sync
        .backend
        .tips
        .extend([3, 4, 4, 4].map(|n| client(n).info));
    let limits = CoreLimits {
        max_tx_bytes_per_sync: tx.raw_bytes().len(),
        ..Default::default()
    };
    let before = r.store.0.clone();
    assert!(matches!(
        scan(&mut r, limits),
        Err(SyncError::SyncIncomplete)
    ));
    assert_eq!(
        r.sync
            .backend
            .calls
            .iter()
            .filter(|&&s| s == "rpc.gettransaction")
            .count(),
        2
    );
    r.unchanged(&before);
}

#[test]
fn c3_unspent_adds_omitted_funding_tx() {
    let mut r = Run::new(wallet(), client(3));
    let tx = received(1);
    r.sync.backend.add(&tx, Some((2, hash(2))));
    r.sync.backend.entries.clear();
    r.sync.backend.unspent(&tx);
    assert_eq!(scan(&mut r, CoreLimits::default()).unwrap()[&tx.txid()], tx);
}

#[test]
fn c3_cache_requires_byte_equality_even_on_same_txid() {
    let mut r = Run::new(wallet(), client(3));
    let tx = received(1);
    let other = payment(&[prev(1)], 100, own(), 10);
    assert_eq!(tx.txid(), other.txid());
    r.sync.session.bind(&r.live);
    r.sync.session.raw_cache.insert(tx.txid(), tx.clone());
    r.sync.backend.add(&other, Some((2, hash(2))));
    assert_eq!(
        scan(&mut r, CoreLimits::default()).unwrap()[&tx.txid()],
        other
    );
    let id = convert::rpc_id(tx.txid());
    r.sync.backend.raw.get_mut(&id).unwrap().raw_tx = received(2).raw_bytes().to_vec();
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::Wallet(WalletError::TxidMismatch))
    ));
}

#[test]
fn c3_cache_cannot_hide_changed_metadata() {
    let mut r = Run::new(wallet(), client(3));
    let tx = received(1);
    r.sync.session.bind(&r.live);
    r.sync.session.raw_cache.insert(tx.txid(), tx.clone());
    let id = r.sync.backend.add(&tx, Some((2, hash(2))));
    assert_eq!(scan(&mut r, CoreLimits::default()).unwrap()[&tx.txid()], tx);
    r.sync.backend.raw.get_mut(&id).unwrap().confirmations = 3;
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::BackendFailed(_))
    ));
}
#[test]
fn c3_checks_retained_header_hash() {
    let mut r = Run::new(super::chain::with_headers(2), client(3));
    r.sync.backend.follow_headers(&r.live);
    r.sync.backend.add(&received(1), Some((1, hash(1))));
    assert!(matches!(
        scan(&mut r, CoreLimits::default()),
        Err(SyncError::BackendFailed(_))
    ));
}
