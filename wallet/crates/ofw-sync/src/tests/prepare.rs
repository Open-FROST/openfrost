use super::fixtures::*;
use super::mock::Import;
use crate::{Calls, CoreLimits, SyncError};
use bitcoin::bip32::Xpub;
use ofw_wallet::{
    Checkpoint, DerivationState, KeychainKind, StoredTx, SyncUpdate, WalletDescriptor, WalletState,
};

pub(super) fn ranged() -> WalletState {
    const XPUB:&str="xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
    let mut key = XPUB.parse::<Xpub>().unwrap();
    key.network = bitcoin::NetworkKind::Test;
    let desc = WalletDescriptor::parse(&format!("tr({key}/<0;1>/*)"), NET).unwrap();
    WalletState::new(
        DerivationState::new(desc, 1).unwrap(),
        1,
        Checkpoint::genesis(NET),
    )
    .unwrap()
}

pub(super) fn pruned() -> Run {
    let mut c = client(12);
    c.info.pruned = true;
    c.info.prune_height = Some(5);
    c.imports.push_back(Import::Partial);
    Run::new(ranged(), c)
}

fn prepare(r: &mut Run) -> Result<(), SyncError> {
    let s = &mut r.sync.session;
    s.bind(&r.live);
    let mut calls = Calls::new(&mut r.sync.backend, &r.live, CoreLimits::default());
    let chain = calls.precheck(&r.live)?;
    calls.prepare(s, &r.live, &chain, 0)
}

#[test]
fn c2_partial_import_widens_both_branches() {
    let mut r = pruned();
    prepare(&mut r).unwrap();
    assert_eq!(r.sync.backend.ranges, [Some((0, 0)), Some((0, 1001))]);
    assert_eq!(r.sync.session.imported_range_end, Some(1001));
    assert_eq!(r.sync.session.pending_clamped_from, Some(1));
    assert_eq!(r.sync.session.pending_rescan_from, None);
}

#[test]
fn c2_rpc_widening_stops_at_three_retries() {
    let mut r = pruned();
    r.sync.backend.imports.extend([Import::Rpc; 4]);
    assert!(prepare(&mut r).is_err());
    assert_eq!(r.sync.backend.ranges.len(), 4);
    assert_eq!(r.sync.session.pending_rescan_from, Some(5));
    assert_eq!(r.sync.session.pending_clamped_from, Some(1));
}

#[test]
fn c2_pending_rescan_follows_pruning() {
    let mut r = pruned();
    r.sync.backend.imports.push_back(Import::RescanFailed);
    assert!(matches!(prepare(&mut r), Err(SyncError::RescanPending(_))));
    assert_eq!(r.sync.session.pending_rescan_from, Some(5));
    r.sync.backend.info.prune_height = Some(9);
    prepare(&mut r).unwrap();
    assert_eq!(r.sync.backend.starts, [9]);
    assert_eq!(r.sync.session.pending_rescan_from, None);
    assert_eq!(r.sync.session.pending_clamped_from, Some(1));
    assert_eq!(r.sync.session.pruned_horizon, Some(9));
}

#[test]
fn c2_gap_follows_fresh_then_preserved_outputs() {
    let mut w = ranged();
    let script = |n| w.derivation().script_at(KeychainKind::External, n).unwrap();
    let at_one = payment(&[prev(1)], 20, script(1), 0);
    let first = payment(&[prev(2)], 20, script(0), 0);
    let child = payment(
        &[bitcoin::OutPoint::new(at_one.txid(), 0)],
        10,
        w.derivation().script_at(KeychainKind::Internal, 0).unwrap(),
        0,
    );
    let records = vec![at_one, child]
        .into_iter()
        .map(|tx| StoredTx::core_confirmed(tx, 2, hash(2)))
        .collect();
    w.apply_sync_update(SyncUpdate::core((2, hash(2)), records))
        .unwrap();
    assert_eq!(w.derivation().derived_count(KeychainKind::External), 1);
    assert_eq!(crate::prepare::required_end(&w, [&first]).unwrap(), 2);
}

#[test]
fn c2_recognizes_equivalent_hardened_origin_spelling() {
    let text = ranged().derivation().descriptor().to_canonical_string();
    let body = text
        .split_once('#')
        .unwrap()
        .0
        .replacen("tr(", "tr([deadbeef/86'/1'/0']", 1);
    let desc = WalletDescriptor::parse(&body, NET).unwrap();
    let w = WalletState::new(
        DerivationState::new(desc, 1).unwrap(),
        1,
        Checkpoint::genesis(NET),
    )
    .unwrap();
    let mut r = Run::new(w, client(9));
    r.sync().unwrap();
    for d in &mut r.sync.backend.descriptors {
        let body = d.desc.split_once('#').unwrap().0.replace('\'', "h");
        d.desc = ofw_wallet::attach_descriptor_checksum(&body).unwrap();
        d.range = Some((0, 1000));
    }
    r.sync().unwrap();
    assert_eq!(r.sync.backend.ranges.len(), 1);
}
