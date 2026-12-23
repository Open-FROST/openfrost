use super::fixtures::*;
use crate::*;

fn padded(tag: u8, size: usize) -> VerifiedTx {
    payment(&[prev(tag)], 100, own(), size)
}

fn warning(count: usize) -> Vec<SyncWarning> {
    vec![SyncWarning::EvictedUntrusted { count }]
}

#[test]
fn i8_four_mib_per_round_evicts_smallest_txids_and_reports_the_count() {
    let mut state = wallet();
    let mut expected = Vec::new();
    for start in [1, 5] {
        let batch: Vec<_> = (start..start + 4)
            .map(|tag| padded(tag, MIB - 256))
            .collect();
        expected.extend(batch.iter().map(VerifiedTx::txid));
        expected.sort();
        let removed = expected.len() - 2;
        expected.drain(..removed);
        let update = core(1, batch.into_iter().rev().map(pending).collect());
        let report = state.apply_sync_update(update).unwrap();
        assert_eq!(report.warnings, warning(removed));
        assert_eq!(state.txs().keys().copied().collect::<Vec<_>>(), expected);
        assert_eq!(roundtrip(&state).balance().untrusted_pending_sats, 200);
    }
}

#[test]
fn i8_wallet_spends_broadcasts_labeled_and_trusted_transactions_survive() {
    let mut state = wallet();
    let (parent, funding) = (received(1), received(2));
    let child = payment(&[first(&parent)], 50, own(), 0);
    let change = payment(&[first(&funding)], 40, own(), 0);
    let mut batch = vec![
        confirmed(funding, 1),
        confirmed(parent, 1),
        pending(child.clone()),
        StoredTx::pending(change, true, true),
    ];
    batch.extend([3, 4, 5, 6].map(|tag| pending(received(tag))));
    state.replace_labels(protected_labels()).unwrap();
    let mut update = core(1, batch);
    update.broadcast_txids.insert(received(5).txid());
    update.max_untrusted_bytes = child.raw_bytes().len();
    assert_eq!(
        state.apply_sync_update(update).unwrap().warnings,
        warning(1)
    );
    assert_eq!(roundtrip(&state).txs().len(), 7);
    assert!(!state.txs().contains_key(&received(6).txid()));
    let mut zero = core(2, vec![]);
    zero.broadcast_txids.insert(received(5).txid());
    zero.max_untrusted_bytes = 0;
    assert_eq!(state.apply_sync_update(zero).unwrap().warnings, warning(1));
    assert_eq!(roundtrip(&state).txs().len(), 6);
    assert_eq!(state.balance().trusted_pending_sats, 40);
}

fn protected_labels() -> LabelStore {
    let mut labels = LabelStore::new(NET);
    let labeled = received(3);
    labels
        .set_label(Bip329Type::Tx, &labeled.txid().to_string(), None, "keep")
        .unwrap();
    let output = received(4);
    labels
        .set_label(
            Bip329Type::Output,
            &first(&output).to_string(),
            Some("tr([00000001])"),
            "keep",
        )
        .unwrap();
    labels
}

#[test]
fn i8_retains_the_funding_record_of_a_protected_spend() {
    let mut state = wallet();
    let parent = received(1);
    let child = payment(&[first(&parent)], 5, own(), 0);
    let mut update = core(1, vec![pending(parent), pending(child.clone())]);
    update.broadcast_txids.insert(child.txid());
    update.max_untrusted_bytes = 0;
    state.apply_sync_update(update).unwrap();
    assert_eq!(roundtrip(&state).txs().len(), 2);
}

fn large_labels() -> LabelStore {
    let mut labels = LabelStore::new(NET);
    let text = "a".repeat(MAX_LABEL_BYTES);
    for tag in 1..=11 * MIB / MAX_LABEL_BYTES {
        labels
            .set_label(
                Bip329Type::Tx,
                &prev(tag as u8).txid.to_string(),
                None,
                &text,
            )
            .unwrap();
    }
    labels
}

#[test]
fn i1_compact_before_measuring_labels_headers_and_transactions() {
    let mut state = wallet();
    state.replace_labels(large_labels()).unwrap();
    let headers = chain(2 * DIFFICULTY_INTERVAL, 1);
    let before = state.to_snapshot_bytes();
    let make = |padding| {
        let txs = (1..=2)
            .map(|tag| proved(padded(tag, padding), &headers, 1 + u64::from(tag)))
            .collect();
        SyncUpdate::headers(headers.clone(), 0, txs)
    };
    assert_eq!(
        state.apply_sync_update(make(3 * MIB)),
        Err(WalletError::SnapshotFull)
    );
    assert!(state.to_snapshot_bytes() == before);
    state.apply_sync_update(make(19 * MIB / 8)).unwrap();
    assert_eq!(
        state.header_chain().checkpoint().height(),
        DIFFICULTY_INTERVAL
    );
    let size = state.to_snapshot_bytes().len();
    assert!(size + DIFFICULTY_INTERVAL as usize * 80 > MAX_SNAPSHOT_BYTES);
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 200);
}

fn fill_snapshot() -> WalletState {
    let mut state = wallet();
    let batch = (1..=5)
        .map(|tag| confirmed(padded(tag, 3 * MIB), 1))
        .collect();
    state.apply_sync_update(core(1, batch)).unwrap();
    let mut probe = state.clone();
    probe
        .apply_sync_update(core(1, vec![confirmed(padded(6, MIB / 2), 1)]))
        .unwrap();
    let padding = MIB / 2 + MAX_SNAPSHOT_BYTES - probe.to_snapshot_bytes().len();
    let mut update = core(
        1,
        vec![confirmed(padded(6, padding), 1), pending(received(7))],
    );
    update.max_untrusted_bytes = usize::MAX;
    let report = state.apply_sync_update(update).unwrap();
    assert_eq!(report.warnings, warning(1));
    state
}

#[test]
fn i8_exact_cap_extra_eviction_and_confirmed_history_overflow() {
    let mut state = fill_snapshot();
    let saved = roundtrip(&state).to_snapshot_bytes();
    assert_eq!(saved.len(), MAX_SNAPSHOT_BYTES);
    let extra = core(2, vec![confirmed(received(8), 2)]);
    assert_eq!(
        state.apply_sync_update(extra),
        Err(WalletError::SnapshotFull)
    );
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Tx, &received(7).txid().to_string(), None, "x")
        .unwrap();
    assert_eq!(state.replace_labels(labels), Err(WalletError::SnapshotFull));
    assert!(state.to_snapshot_bytes() == saved);
}

#[test]
fn i8_a_spendable_flag_alone_protects_a_pending_receipt() {
    for spendable in [true, false] {
        let mut state = wallet();
        let tx = received(1);
        let mut labels = state.labels().clone();
        labels.set_output_spendable(first(&tx), spendable).unwrap();
        state.replace_labels(labels).unwrap();
        let mut update = core(1, vec![pending(tx.clone())]);
        update.max_untrusted_bytes = 0;
        assert!(state.apply_sync_update(update).unwrap().warnings.is_empty());
        assert_eq!(roundtrip(&state).utxos()[&first(&tx)].frozen, !spendable);
    }
}
