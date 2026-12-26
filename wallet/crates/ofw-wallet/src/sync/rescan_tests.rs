use super::fixtures::*;
use super::rescan_case::*;
use crate::WalletError::*;
use crate::*;

#[test]
fn a_plain_sync_refuses_a_payment_below_the_checkpoint() {
    let case = Case::new();
    let current = case.state.header_chain().clone();
    let found = case.found(&case.full);
    let plain = SyncUpdate::headers(current, DEPTH, vec![found.clone()]);
    refuse(&case.state, plain, InvalidTransaction);
    let earlier = SyncUpdate::headers(case.rebuilt(0, TIP), DEPTH, vec![found]);
    refuse(&case.state, earlier, InvalidCheckpoint);
}

#[test]
fn a_rescan_finds_a_payment_below_the_checkpoint_and_keeps_the_rest() {
    let case = Case::new();
    let old = &case.state;
    let id = case.lost[1].txid();
    let used = |s: &WalletState| s.derivation().highest_used(KeychainKind::External);
    for start in [0, PERIOD] {
        let mut state = roundtrip(old);
        let report = state.apply_sync_update(case.rescan(start)).unwrap();
        assert_eq!(report, SyncReport::default());
        let state = roundtrip(&state);
        assert_eq!(state.tip(), old.tip());
        assert_eq!(state.header_chain(), old.header_chain());
        assert_eq!(state.birthday_height(), old.birthday_height());
        assert_eq!(state.labels(), old.labels());
        let mut txs = old.txs().clone();
        txs.insert(id, case.found(&case.full));
        assert_eq!(state.txs(), &txs);
        assert_eq!((used(old), used(&state)), (Some(0), Some(1)));
        // The spend was a receipt until its funding turned up.
        assert_eq!(state.balance(), old.balance());
        let history = state.transactions();
        assert_eq!(history[&id].received_sats, 100);
        assert_eq!(history.values().map(|t| t.spent_sats).sum::<u64>(), 100);
    }
}

#[test]
fn every_backend_continues_after_a_rescan() {
    let case = Case::new();
    let id = case.lost[1].txid();
    let mut rescanned = case.state.clone();
    rescanned.apply_sync_update(case.rescan(0)).unwrap();
    let mut next = rescanned.header_chain().clone();
    let raw = *case.full.header_bytes_at(TIP + 1).unwrap();
    next.apply_headers(TIP + 1, &[raw]).unwrap();
    let block = case.full.hash_at(LOST_AT).unwrap();
    let again = StoredTx::core_confirmed(case.lost[1].clone(), LOST_AT, block);
    for update in [
        SyncUpdate::headers(next, DEPTH, vec![]),
        SyncUpdate::core(case.full.tip(), vec![again.clone()]),
        SyncUpdate::core_reorg((TIP, hash(1)), TIP - 1, vec![again]),
    ] {
        let tip = update.tip;
        let mut state = roundtrip(&rescanned);
        state.apply_sync_update(update).unwrap();
        let mut state = roundtrip(&state);
        assert_eq!(state.tip(), tip);
        assert_eq!(state.txs()[&id], rescanned.txs()[&id]);
        assert_eq!(state.balance(), rescanned.balance());
        // The checkpoint protects the found payment like any other old confirmation.
        let lost = SyncUpdate::core((TIP + 2, hash(2)), vec![pending(case.lost[1].clone())]);
        refuse(&state, lost, ReorgBelowCheckpoint);
        // A Core tip that the header chain doesn't know yet stops a second rescan.
        let second = state.apply_sync_update(case.rescan(0));
        assert_eq!(second, Err(InsufficientChainWork));
    }
}

#[test]
fn a_rescan_after_core_must_reach_the_core_tip() {
    let case = Case::new();
    let mut state = case.state.clone();
    state
        .apply_sync_update(SyncUpdate::core(case.full.tip(), vec![]))
        .unwrap();
    let state = roundtrip(&state);
    refuse(&state, case.rescan(PERIOD), InsufficientChainWork);
    let chain = case.rebuilt(PERIOD, TIP + 1);
    let found = case.found(&chain);
    let mut live = state.clone();
    live.apply_sync_update(SyncUpdate::rescan(chain, DEPTH, vec![found]))
        .unwrap();
    let live = roundtrip(&live);
    assert_eq!(live.tip(), case.full.tip());
    assert_eq!(live.header_chain().tip(), case.full.tip());
    assert_eq!(live.txs().len(), state.txs().len() + 1);
}

#[test]
fn a_rescan_refuses_another_chain_and_a_checkpoint_that_is_not_earlier() {
    let case = Case::new();
    let old = &case.state;
    let rescan = |chain| SyncUpdate::rescan(chain, DEPTH, vec![]);
    let same = old.header_chain().clone();
    refuse(old, rescan(same), InvalidCheckpoint);
    refuse(old, rescan(case.rebuilt(TIP, TIP)), InvalidCheckpoint);
    refuse(
        &ranged(Checkpoint::genesis(NET)),
        rescan(case.rebuilt(0, TIP)),
        InvalidCheckpoint,
    );
    refuse(old, rescan(case.rebuilt(0, TIP - 1)), InsufficientChainWork);
    // A longer fork needs a plain sync first, even if it has more work.
    refuse(old, rescan(chain(TIP + 2, 2)), InsufficientChainWork);
    let main = HeaderChain::new(Checkpoint::genesis(WalletNetwork::Main));
    refuse(old, rescan(main), WrongNetwork);
    let chain = case.rebuilt(0, TIP);
    let trusted = StoredTx::pending(received(4), true, true);
    let update = SyncUpdate::rescan(chain.clone(), DEPTH, vec![trusted]);
    refuse(old, update, UntrustedSource);
    // A failure late in the batch keeps the old chain and checkpoint as well.
    let found = case.found(&chain);
    let update = SyncUpdate::rescan(chain, DEPTH, vec![found.clone(), found]);
    refuse(old, update, InvalidTransaction);
}

#[test]
fn a_wrong_committed_checkpoint_stops_the_rescan() {
    let case = Case::new();
    let good = case.rebuilt(FLOOR, TIP).checkpoint();
    let times = std::array::from_fn(|i| good.prior_times()[i]);
    let cp = Checkpoint::new(NET, FLOOR, hash(1), good.bits(), good.time(), times).unwrap();
    let mut state = ranged(cp);
    let tip = case.rebuilt(FLOOR, TIP).tip();
    state
        .apply_sync_update(SyncUpdate::core(tip, vec![]))
        .unwrap();
    refuse(&state, case.rescan(0), BrokenHeaderChain);
}

#[test]
fn a_rescan_never_leaves_the_checkpoint_lower_than_before() {
    let case = Case::new();
    let chain = case.rebuilt(0, TIP);
    let mut state = case.state.clone();
    state
        .apply_sync_update(SyncUpdate::rescan(chain, TIP, vec![]))
        .unwrap();
    assert_eq!(state.to_snapshot_bytes(), case.state.to_snapshot_bytes());
}

#[test]
fn a_fault_during_a_rescan_leaves_the_old_wallet_and_a_retry_finishes() {
    let case = Case::new();
    sweep_faults(&case.state, || case.rescan(0));
}

#[test]
fn a_rescan_checks_old_anchors_down_to_its_own_checkpoint() {
    let case = Case::new();
    for (height, start, refused) in [
        (LOST_AT + 1, 0, true),
        (LOST_AT + 1, PERIOD, true),
        (PERIOD - 1, 0, true),
        (PERIOD - 1, PERIOD, false),
    ] {
        let mut state = case.state.clone();
        let odd = StoredTx::core_confirmed(paid(&[prev(5)], 100, 0), height, hash(5));
        state
            .apply_sync_update(SyncUpdate::core(state.tip(), vec![odd.clone()]))
            .unwrap();
        if refused {
            refuse(&state, case.rescan(start), InvalidTransaction);
            continue;
        }
        state.apply_sync_update(case.rescan(start)).unwrap();
        assert_eq!(roundtrip(&state).txs()[&odd.verified().txid()], odd);
    }
}
