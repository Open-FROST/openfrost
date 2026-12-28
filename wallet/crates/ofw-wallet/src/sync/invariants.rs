use bitcoin::{OutPoint, ScriptBuf};

use super::fixtures::*;
use crate::*;

#[test]
fn i1_canonical_snapshot_rejects_corruption_truncation_and_wrong_network() {
    let mut state = wallet();
    let tx = received(1);
    let mut labels = state.labels().clone();
    let op = first(&tx);
    labels.set_output_spendable(op, false).unwrap();
    labels
        .set_label(Bip329Type::Tx, &tx.txid().to_string(), None, "rent")
        .unwrap();
    state.replace_labels(labels).unwrap();
    state
        .apply_sync_update(core(1, vec![confirmed(tx, 1)]))
        .unwrap();
    assert_eq!(state.balance().frozen_sats, 100);
    assert_eq!(state.balance().spendable_sats, 0);
    assert!(!format!("{state:?}").contains("rent"));
    reject_bad_snapshots(roundtrip(&state).to_snapshot_bytes());
}

fn reject_bad_snapshots(mut bytes: Vec<u8>) {
    let restore = |b: &[u8]| WalletState::from_snapshot_bytes(b, NET);
    assert!(restore(&bytes[..bytes.len() - 1]).is_err());
    assert!(matches!(
        WalletState::from_snapshot_bytes(&bytes, WalletNetwork::Main),
        Err(WalletError::WrongNetwork)
    ));
    bytes.push(0);
    assert!(restore(&bytes).is_err());
    assert!(restore(&vec![0; MAX_SNAPSHOT_BYTES + 1]).is_err());
    bytes.pop();
    let pos = bytes.windows(32).position(|w| w == [1; 32]).unwrap();
    bytes[pos] ^= 1;
    assert!(restore(&bytes).is_err());
}

#[test]
fn i2_tip_floor_and_hash_hold_across_header_and_core_updates() {
    let mut state = wallet();
    let active = chain(3, 1);
    state
        .apply_sync_update(SyncUpdate::headers(active.clone(), 2, vec![]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    for update in [core(2, vec![]), core(u64::MAX, vec![]), core(3, vec![])] {
        assert!(state.apply_sync_update(update).is_err());
        assert_eq!(state.to_snapshot_bytes(), before);
    }
    let equal_work = SyncUpdate::headers(chain(3, 2), 3, vec![]);
    assert_eq!(
        state.apply_sync_update(equal_work),
        Err(WalletError::InsufficientChainWork)
    );
    assert_eq!(state.to_snapshot_bytes(), before);
    state.apply_sync_update(core(4, vec![])).unwrap();
    assert!(state
        .apply_sync_update(SyncUpdate::headers(active, 2, vec![]))
        .is_err());
    assert_eq!(roundtrip(&state).tip().0, 4);
}

#[test]
fn i3_reconfirmation_preserves_the_proof_and_forbids_anchor_changes() {
    let mut state = wallet();
    let headers = chain(3, 1);
    let tx = received(9);
    let proof = proved(tx.clone(), &headers, 2);
    let anchor = proof.anchor;
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 2, vec![proof]))
        .unwrap();
    let repeated = StoredTx::core_confirmed(tx.clone(), 2, headers.hash_at(2).unwrap());
    state.apply_sync_update(core(4, vec![repeated])).unwrap();
    let mut restored = roundtrip(&state);
    let before = restored.to_snapshot_bytes();
    for change in [
        confirmed(tx.clone(), 1),
        pending(tx.clone()),
        StoredTx::conflicted(tx.clone()),
    ] {
        assert!(restored.apply_sync_update(core(5, vec![change])).is_err());
        assert_eq!(restored.to_snapshot_bytes(), before);
    }
    assert_eq!(restored.txs()[&tx.txid()].anchor, anchor);
}

#[test]
fn i4_compaction_and_reset_retain_prior_times_and_protect_old_anchors() {
    let mut state = wallet();
    let period = DIFFICULTY_INTERVAL;
    let headers = chain(3 * period, 1);
    let txs = vec![
        proved(received(1), &headers, 1),
        proved(received(2), &headers, period),
    ];
    state
        .apply_sync_update(SyncUpdate::headers(headers, period + 1, txs))
        .unwrap();
    let cp = state.header_chain().checkpoint();
    assert_eq!(cp.height(), period);
    let first = Checkpoint::genesis(NET).time() + period as u32 - PRIOR_TIMES_LEN as u32;
    assert_eq!(
        cp.prior_times(),
        std::array::from_fn::<_, PRIOR_TIMES_LEN, _>(|i| first + i as u32)
    );
    let mut restored = roundtrip(&state);
    restored
        .apply_sync_update(core(3 * period + 1, vec![]))
        .unwrap();
    assert_eq!(restored.header_chain().tip().0, period);
    assert_eq!(roundtrip(&restored).header_chain().checkpoint(), cp);
    for tag in [1, 2] {
        assert!(restored
            .apply_sync_update(core(3 * period + 2, vec![pending(received(tag))]))
            .is_err());
    }
}

#[test]
fn i7_checks_even_foreign_parents_before_filtering() {
    let coinbase = payment(&[OutPoint::null()], 100, own(), 0);
    let foreign = payment(&[prev(1)], MAX_MONEY, ScriptBuf::new(), 0);
    let small = payment(&[prev(2)], 1, ScriptBuf::new(), 0);
    let parents = [coinbase.clone(), foreign.clone(), small.clone()];
    let bad = [
        coinbase.clone(),
        payment(&[first(&coinbase)], 99, own(), 0),
        payment(&[OutPoint::new(foreign.txid(), 1)], 1, own(), 0),
        payment(&[first(&foreign), first(&small)], 1, own(), 0),
        payment(&[first(&small)], 2, own(), 0),
    ];
    for tx in bad {
        let mut entries: Vec<_> = parents.iter().cloned().map(|p| confirmed(p, 1)).collect();
        if tx.is_coinbase() {
            entries.clear();
        }
        entries.push(pending(tx));
        let mut state = wallet();
        assert_eq!(
            state.apply_sync_update(core(2, entries)),
            Err(WalletError::InvalidTransaction)
        );
        assert!(state.txs().is_empty());
    }
}

#[test]
fn i7_trust_requires_active_mempool_and_reorg_marks_missing_transactions() {
    let mut state = wallet();
    let headers = chain(2, 1);
    let parent = received(1);
    let child = payment(&[first(&parent)], 80, own(), 0);
    let proof = vec![proved(parent.clone(), &headers, 2)];
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 2, proof))
        .unwrap();
    for (active, trusted_sats) in [(false, 0), (true, 80)] {
        let txs = vec![StoredTx::pending(child.clone(), active, true)];
        state
            .apply_sync_update(SyncUpdate::core(headers.tip(), txs))
            .unwrap();
        assert_eq!(state.balance().trusted_pending_sats, trusted_sats);
    }
    // Core resets the header suffix, and the fork has to compete with it.
    state
        .apply_sync_update(SyncUpdate::headers(headers, 2, vec![]))
        .unwrap();
    let fork = chain(3, 2);
    state
        .apply_sync_update(SyncUpdate::headers(fork, 2, vec![]))
        .unwrap();
    let restored = roundtrip(&state);
    let old = &restored.txs()[&parent.txid()];
    assert!(old.anchor.is_none() && old.server_conflicted);
    assert!(!old.active_mempool && !old.source_trusted);
    assert!(restored.transactions()[&child.txid()].conflicted);
    assert_eq!(restored.balance(), Balance::default());
}

#[test]
fn i7_confirmed_spend_beats_mempool_and_conflicts_propagate() {
    let parent = received(1);
    let lose = payment(&[first(&parent)], 95, own(), 0);
    let child = payment(&[first(&lose)], 90, own(), 0);
    let win = payment(&[first(&parent)], 80, own(), 0);
    let mut state = wallet();
    let entries = vec![
        pending(child.clone()),
        confirmed(win, 2),
        pending(lose),
        confirmed(parent, 1),
    ];
    state.apply_sync_update(core(3, entries)).unwrap();
    assert_eq!(state.balance().confirmed_sats, 80);
    assert_eq!(state.utxos().len(), 1);
    assert!(roundtrip(&state).transactions()[&child.txid()].conflicted);
}
