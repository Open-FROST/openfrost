use bitcoin::{OutPoint, ScriptBuf};

use super::fixtures::*;
use crate::*;

#[test]
fn i7_rejects_a_pending_spend_of_a_foreign_orphan_before_filtering() {
    let orphan = payment(&[OutPoint::null()], 100, ScriptBuf::new(), 0);
    let child = payment(&[first(&orphan)], 99, own(), 0);
    let entries = vec![StoredTx::conflicted(orphan), pending(child)];
    let mut state = wallet();
    assert_eq!(
        state.apply_sync_update(core(1, entries)),
        Err(WalletError::InvalidTransaction)
    );
    assert!(state.utxos().is_empty());
}

#[test]
fn i7_coinbase_becomes_spendable_for_the_next_block_at_maturity() {
    let mut state = wallet();
    let coinbase = payment(&[OutPoint::null()], 100, own(), 0);
    let child = payment(&[first(&coinbase)], 96, own(), 0);
    let immature = COINBASE_MATURITY - 1;
    state
        .apply_sync_update(core(immature, vec![confirmed(coinbase, 1)]))
        .unwrap();
    assert_eq!(state.balance().immature_sats, 100);
    let spend = StoredTx::pending(child, true, true);
    assert!(state
        .apply_sync_update(core(immature, vec![spend.clone()]))
        .is_err());
    state
        .apply_sync_update(core(COINBASE_MATURITY, vec![spend]))
        .unwrap();
    assert_eq!(roundtrip(&state).balance().spendable_sats, 96);
}

#[test]
fn i3_reanchor_only_on_a_stronger_fork_within_the_depth_limit() {
    let mut state = wallet();
    let chain_a = chain(2, 1);
    let tx = received(1);
    let item = proved(tx.clone(), &chain_a, 1);
    state
        .apply_sync_update(SyncUpdate::headers(chain_a, 2, vec![item]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    let fork = chain(3, 2);
    let replacement = proved(tx.clone(), &fork, 3);
    let update = |limit| SyncUpdate::headers(fork.clone(), limit, vec![replacement.clone()]);
    assert_eq!(
        state.apply_sync_update(update(1)),
        Err(WalletError::BrokenHeaderChain)
    );
    assert_eq!(state.to_snapshot_bytes(), before);
    state.apply_sync_update(update(2)).unwrap();
    assert_eq!(roundtrip(&state).txs()[&tx.txid()], replacement);
}

#[test]
fn i3_retained_headers_and_same_height_confirmations_must_agree() {
    let mut state = wallet();
    let active = chain(2, 1);
    state
        .apply_sync_update(SyncUpdate::headers(active, 2, vec![]))
        .unwrap();
    let old = state.to_snapshot_bytes();
    let bad = confirmed(received(1), 1);
    assert!(state.apply_sync_update(core(4, vec![bad])).is_err());
    assert_eq!(state.to_snapshot_bytes(), old);
    let entries = vec![
        confirmed(received(2), 3),
        StoredTx::core_confirmed(received(3), 3, hash(4)),
    ];
    assert!(state.apply_sync_update(core(4, entries)).is_err());
    assert_eq!(state.to_snapshot_bytes(), old);
}

#[test]
fn i1_raw_bytes_and_saved_headers_are_rechecked_on_load() {
    let mut state = wallet();
    let headers = chain(2, 1);
    let tx = received(1);
    let proof = proved(tx.clone(), &headers, 2);
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 2, vec![proof]))
        .unwrap();
    let encoded = state.to_snapshot_bytes();
    for target in [tx.raw_bytes(), &headers.header_bytes_at(1).unwrap()[..]] {
        let mut corrupted = encoded.clone();
        let position = encoded
            .windows(target.len())
            .position(|w| w == target)
            .unwrap();
        corrupted[position] ^= 1;
        assert!(WalletState::from_snapshot_bytes(&corrupted, NET).is_err());
    }
}

#[test]
fn i1_ranged_wallet_restores_reveals_and_out_of_order_gap_discovery() {
    const DESC: &str = "tr(xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ/<0;1>/*)";
    let desc = WalletDescriptor::parse(DESC, WalletNetwork::Main).unwrap();
    let mut d = DerivationState::new(desc, 1).unwrap();
    d.reveal_next(KeychainKind::External).unwrap();
    let branch = KeychainKind::Internal;
    let mut entries = Vec::new();
    for n in (0..4).rev() {
        let script = d.script_at(branch, n).unwrap();
        entries.push(confirmed(payment(&[prev(n as u8)], 50, script, 0), 1));
    }
    let mut state = WalletState::new(d, 42, Checkpoint::genesis(WalletNetwork::Main)).unwrap();
    state.apply_sync_update(core(50, entries)).unwrap();
    let restored = roundtrip(&state);
    assert_eq!(restored.birthday_height(), 42);
    assert_eq!(
        restored
            .derivation()
            .highest_revealed(KeychainKind::External),
        Some(0)
    );
    assert_eq!(restored.derivation().highest_used(branch), Some(3));
    assert_eq!(restored.derivation().derived_count(branch), 5);
    assert_eq!(restored.balance().confirmed_sats, 200);
}

#[test]
fn i8_an_input_label_protects_its_transaction_across_reload() {
    let mut state = wallet();
    let tx = received(1);
    let mut labels = LabelStore::new(NET);
    labels
        .set_label(Bip329Type::Input, &first(&tx).to_string(), None, "a")
        .unwrap();
    state.replace_labels(labels).unwrap();
    let mut update = core(1, vec![pending(tx.clone())]);
    update.max_untrusted_bytes = 0;
    assert!(state.apply_sync_update(update).unwrap().warnings.is_empty());
    assert!(roundtrip(&state).txs().contains_key(&tx.txid()));
}

#[test]
fn i7_reorg_of_a_mature_coinbase_does_not_strand_its_pending_child() {
    let mut state = wallet();
    let headers = chain(COINBASE_MATURITY, 1);
    let reward = payment(&[OutPoint::null()], 100, own(), 0);
    let spend = payment(&[first(&reward)], 90, own(), 0);
    let mut mined = proved(reward, &headers, 1);
    mined.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 0 };
    let batch = vec![mined, pending(spend.clone())];
    state
        .apply_sync_update(SyncUpdate::headers(headers, COINBASE_MATURITY, batch))
        .unwrap();
    let fork = chain(COINBASE_MATURITY + 1, 2);
    state
        .apply_sync_update(SyncUpdate::headers(fork, COINBASE_MATURITY, vec![]))
        .unwrap();
    assert!(roundtrip(&state).transactions()[&spend.txid()].conflicted);
    assert_eq!(state.balance(), Balance::default());
}

#[test]
fn i1_rejects_impossible_record_counts_before_touching_a_bad_tx() {
    // An empty wallet ends with two u32 lengths for transactions and label bytes.
    let mut bytes = wallet().to_snapshot_bytes();
    bytes.truncate(bytes.len() - 2 * size_of::<u32>());
    let mut malformed = vec![0; size_of::<bitcoin::Txid>()];
    malformed.extend_from_slice(&1u32.to_le_bytes());
    malformed.push(0);
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes.extend(malformed);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
        WalletError::InvalidSnapshot
    );
}

#[test]
fn i1_rejects_impossible_label_exports_before_json_parsing() {
    let too_long = vec![b'x'; crate::bip329::MAX_STORE_BYTES];
    let too_many = b"x\n".repeat(MAX_BIP329_RECORDS + 1);
    for body in [too_long, too_many] {
        let mut bytes = wallet().to_snapshot_bytes();
        bytes.truncate(bytes.len() - size_of::<u32>());
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        assert_eq!(
            WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
            WalletError::InvalidSnapshot
        );
    }
}

#[test]
fn i7_restore_cannot_hide_excess_confirmed_value_behind_a_pending_spend() {
    let large = payment(&[prev(1)], MAX_MONEY, own(), 0);
    let small = payment(&[prev(2)], 1, own(), 0);
    let spend = payment(&[first(&small)], 1, ScriptBuf::new(), 0);
    let entries = vec![
        confirmed(large.clone(), 1),
        pending(small.clone()),
        pending(spend),
    ];
    let mut state = wallet();
    state.apply_sync_update(core(2, entries)).unwrap();
    let mut bytes = roundtrip(&state).to_snapshot_bytes();
    // Make the extra satoshi confirmed at the same block without changing the live UTXOs.
    let status = |tx: &VerifiedTx| {
        let raw = tx.raw_bytes();
        bytes.windows(raw.len()).position(|w| w == raw).unwrap() + raw.len()
    };
    let source = status(&large);
    let target = status(&small);
    const CORE_STATUS: usize = 1 + size_of::<u64>() + size_of::<bitcoin::BlockHash>();
    const PENDING_STATUS: usize = 1 + 2;
    let confirmed = bytes[source..source + CORE_STATUS].to_vec();
    bytes.splice(target..target + PENDING_STATUS, confirmed);
    assert_eq!(
        WalletState::from_snapshot_bytes(&bytes, NET).unwrap_err(),
        WalletError::AmountOutOfRange
    );
}

#[test]
fn i7_a_header_batch_cannot_claim_a_trusted_source() {
    let headers = chain(2, 1);
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 2, vec![]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    for active in [false, true] {
        let claim = StoredTx::pending(received(1), active, true);
        let batch = vec![proved(received(2), &headers, 1), claim];
        assert_eq!(
            state.apply_sync_update(SyncUpdate::headers(headers.clone(), 2, batch)),
            Err(WalletError::UntrustedSource)
        );
        assert_eq!(state.to_snapshot_bytes(), before);
        assert!(state.transactions().is_empty());
    }
}

#[test]
fn i7_a_header_batch_keeps_trust_that_core_reported() {
    let headers = chain(1, 1);
    let parent = received(1);
    let change = payment(&[first(&parent)], 80, own(), 0);
    let batch = vec![
        StoredTx::core_confirmed(parent, 1, headers.tip().1),
        StoredTx::pending(change, true, true),
    ];
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::core(headers.tip(), batch))
        .unwrap();
    state
        .apply_sync_update(SyncUpdate::headers(headers, 1, vec![]))
        .unwrap();
    assert_eq!(roundtrip(&state).balance().trusted_pending_sats, 80);
}

#[test]
fn only_the_adapter_warns_that_pruning_shortened_the_rescan() {
    let mut state = wallet();
    let birthday_height = state.birthday_height();
    let mut report = state
        .apply_sync_update(core(5, vec![confirmed(received(1), 5)]))
        .unwrap();
    assert!(report.warnings.is_empty());
    let warning = SyncWarning::ClampedFromBirthday { birthday_height };
    report.warnings.push(warning);
    assert_eq!(report.warnings, [warning]);
}
