use bitcoin::OutPoint;

use super::fixtures::*;
use crate::*;

const FORK_COMMON: u64 = 50;
// Block hashes of a competing branch. The fixtures use the height itself as the tag.
const BRANCH: u8 = 100;

fn mined(tx: VerifiedTx, height: u64) -> StoredTx {
    StoredTx::core_confirmed(tx, height, hash(BRANCH + height as u8))
}

fn reorg(height: u64, common: u64, txs: Vec<StoredTx>) -> SyncUpdate {
    SyncUpdate::core_reorg((height, hash(BRANCH + height as u8)), common, txs)
}

fn reward(value: u64) -> VerifiedTx {
    payment(&[OutPoint::null()], value, own(), 0)
}

fn synced(height: u64, txs: Vec<StoredTx>) -> WalletState {
    let mut state = wallet();
    state.apply_sync_update(core(height, txs)).unwrap();
    state
}

fn refuse(state: &mut WalletState, update: SyncUpdate, error: WalletError) {
    let before = state.to_snapshot_bytes();
    let (balance, utxos) = (state.balance(), state.utxos().clone());
    assert_eq!(state.apply_sync_update(update), Err(error));
    assert_eq!(state.to_snapshot_bytes(), before);
    assert_eq!((state.balance(), state.utxos()), (balance, &utxos));
}

#[test]
fn a_core_fork_can_lower_replace_or_raise_the_tip() {
    for height in [2, 3, 4, 6] {
        let (kept, lost) = (received(1), received(2));
        let batch = vec![confirmed(kept.clone(), 2), confirmed(lost.clone(), 3)];
        let mut state = synced(4, batch);
        let tip = if height == 2 { hash(2) } else { hash(BRANCH) };
        state
            .apply_sync_update(SyncUpdate::core_reorg((height, tip), 2, vec![]))
            .unwrap();
        let state = roundtrip(&state);
        assert_eq!(state.tip(), (height, tip));
        assert_eq!(state.txs()[&kept.txid()], confirmed(kept, 2));
        assert_eq!(state.txs()[&lost.txid()], StoredTx::conflicted(lost));
        assert_eq!(state.balance().confirmed_sats, 100);
    }
}

#[test]
fn a_plain_core_update_still_refuses_every_fork() {
    let tx = received(1);
    let mut state = synced(4, vec![confirmed(tx.clone(), 3)]);
    let work = WalletError::InsufficientChainWork;
    refuse(&mut state, core(3, vec![]), work.clone());
    let replaced = SyncUpdate::core((4, hash(BRANCH)), vec![]);
    refuse(&mut state, replaced, work);
    let moved = core(5, vec![mined(tx, 4)]);
    refuse(&mut state, moved, WalletError::InvalidTransaction);
}

#[test]
fn a_disconnected_proof_never_lends_its_index_to_another_block() {
    let headers = chain(4, 1);
    let (kept, moved) = (received(1), received(2));
    let below = proved(kept.clone(), &headers, 2);
    let batch = vec![below.clone(), proved(moved.clone(), &headers, 3)];
    let mut proven = wallet();
    proven
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 4, batch))
        .unwrap();
    // Core repeats the deeper confirmation without an index.
    let again = StoredTx::core_confirmed(kept.clone(), 2, headers.hash_at(2).unwrap());
    for report in [
        mined(moved.clone(), 3),
        mined(moved.clone(), 4),
        StoredTx::pending(moved.clone(), true, true),
        StoredTx::conflicted(moved.clone()),
    ] {
        let mut state = proven.clone();
        state
            .apply_sync_update(reorg(4, 2, vec![again.clone(), report.clone()]))
            .unwrap();
        let state = roundtrip(&state);
        assert_eq!(state.txs()[&kept.txid()], below);
        assert_eq!(state.txs()[&moved.txid()], report);
        assert_eq!(state.header_chain().tip().0, 0);
    }
}

#[test]
fn a_core_fork_stays_between_the_checkpoint_and_both_tips() {
    let headers = chain(3 * DIFFICULTY_INTERVAL, 1);
    let (mut state, tip) = (wallet(), headers.tip().0);
    let old = proved(received(1), &headers, DIFFICULTY_INTERVAL);
    state
        .apply_sync_update(SyncUpdate::headers(
            headers,
            DIFFICULTY_INTERVAL + 1,
            vec![old.clone()],
        ))
        .unwrap();
    let cp = state.header_chain().checkpoint();
    assert_eq!(cp.height(), DIFFICULTY_INTERVAL);
    let fork = |height, common| SyncUpdate::core_reorg((height, hash(BRANCH)), common, vec![]);
    let floor = WalletError::ReorgBelowCheckpoint;
    refuse(&mut state, fork(tip, cp.height() - 1), floor.clone());
    refuse(&mut state, fork(cp.height() - 1, cp.height()), floor);
    let broken = WalletError::BrokenHeaderChain;
    refuse(&mut state, fork(tip + 2, tip + 1), broken.clone());
    refuse(&mut state, fork(tip - 2, tip - 1), broken.clone());
    refuse(&mut state, fork(cp.height(), cp.height()), broken);
    refuse(&mut state, fork(u64::MAX, tip), WalletError::InvalidHeader);
    // The checkpoint is the only depth limit.
    let back = SyncUpdate::core_reorg((cp.height(), cp.hash()), cp.height(), vec![]);
    state.apply_sync_update(back).unwrap();
    let state = roundtrip(&state);
    assert_eq!(state.tip(), (cp.height(), cp.hash()));
    assert_eq!(state.header_chain().checkpoint(), cp);
    assert_eq!(state.txs()[&received(1).txid()], old);
}

#[test]
fn a_new_tip_must_agree_with_every_known_block() {
    let headers = chain(4, 1);
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 4, vec![]))
        .unwrap();
    let known = |h| headers.hash_at(h).unwrap();
    for (tip, common) in [
        ((3, hash(BRANCH)), 3),
        ((4, known(4)), 2),
        ((3, known(3)), 2),
        ((5, known(4)), 2),
        ((5, known(1)), 2),
    ] {
        let update = SyncUpdate::core_reorg(tip, common, vec![]);
        refuse(&mut state, update, WalletError::BrokenHeaderChain);
    }
    let back = SyncUpdate::core_reorg((3, known(3)), 3, vec![]);
    state.apply_sync_update(back).unwrap();
    assert_eq!(roundtrip(&state).tip(), (3, known(3)));
}

#[test]
fn a_fork_batch_cannot_confirm_in_a_lost_block_or_replace_a_shared_one() {
    let headers = chain(4, 1);
    let (kept, lost) = (received(1), received(2));
    let batch = vec![
        proved(kept.clone(), &headers, 1),
        proved(lost.clone(), &headers, 3),
    ];
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(headers.clone(), 4, batch))
        .unwrap();
    let known = |h| headers.hash_at(h).unwrap();
    let fresh = received(3);
    for entry in [
        StoredTx::core_confirmed(lost.clone(), 3, known(3)),
        StoredTx::core_confirmed(fresh.clone(), 4, known(4)),
        StoredTx::core_confirmed(fresh.clone(), 5, known(3)),
        mined(fresh.clone(), 2),
        mined(fresh, 7),
        proved(lost, &headers, 3),
        mined(kept.clone(), 3),
        pending(kept.clone()),
        StoredTx::conflicted(kept),
    ] {
        let update = reorg(6, 2, vec![entry]);
        refuse(&mut state, update, WalletError::InvalidTransaction);
    }
}

#[test]
fn a_disconnected_reward_takes_its_spends_out_of_the_balance() {
    let reward = reward(100);
    let spend = payment(&[first(&reward)], 90, own(), 0);
    let late = payment(&[first(&reward)], 80, own(), 0);
    let batch = vec![confirmed(reward.clone(), 2), pending(spend.clone())];
    let mut state = synced(COINBASE_MATURITY + 2, batch);
    assert_eq!(state.balance().untrusted_pending_sats, 90);
    let fork = |txs| reorg(COINBASE_MATURITY + 3, 1, txs);
    refuse(
        &mut state,
        fork(vec![pending(late)]),
        WalletError::InvalidTransaction,
    );
    for txs in [
        vec![],
        vec![StoredTx::pending(spend.clone(), true, true)],
        vec![StoredTx::conflicted(reward.clone())],
    ] {
        let mut state = state.clone();
        state.apply_sync_update(fork(txs)).unwrap();
        let state = roundtrip(&state);
        let record = StoredTx::conflicted(reward.clone());
        assert_eq!(state.txs()[&reward.txid()], record);
        assert!(state.transactions()[&spend.txid()].conflicted);
        assert_eq!(state.balance(), Balance::default());
    }
}

#[test]
fn a_disconnected_spend_releases_its_reward_and_an_implied_one_falls_with_it() {
    let end = COINBASE_MATURITY + 1;
    let coinbase = reward(100);
    let spend = payment(&[first(&coinbase)], 90, own(), 0);
    for (parent, value) in [
        (confirmed(coinbase.clone(), 1), 100),
        (pending(coinbase), 0),
    ] {
        let mut state = synced(end, vec![parent, confirmed(spend.clone(), end)]);
        assert_eq!(state.balance().confirmed_sats, 90);
        state
            .apply_sync_update(reorg(end, FORK_COMMON, vec![]))
            .unwrap();
        assert_eq!(roundtrip(&state).balance().confirmed_sats, value);
        // A shorter chain makes the released reward too young again.
        state.apply_sync_update(core_back(60)).unwrap();
        let balance = roundtrip(&state).balance();
        assert_eq!((balance.confirmed_sats, balance.immature_sats), (0, value));
    }
}

fn core_back(height: u64) -> SyncUpdate {
    SyncUpdate::core_reorg((height, hash(u8::MAX)), FORK_COMMON, vec![])
}

#[test]
fn a_header_chain_can_follow_a_core_fork() {
    let headers = chain(4, 1);
    let tx = received(1);
    let mut state = synced(6, vec![confirmed(tx.clone(), 5)]);
    let tip = (3, headers.hash_at(3).unwrap());
    state
        .apply_sync_update(SyncUpdate::core_reorg(tip, 0, vec![]))
        .unwrap();
    let mut state = roundtrip(&state);
    let proof = proved(tx.clone(), &headers, 4);
    state
        .apply_sync_update(SyncUpdate::headers(headers, 4, vec![proof.clone()]))
        .unwrap();
    assert_eq!(roundtrip(&state).txs()[&tx.txid()], proof);
}
