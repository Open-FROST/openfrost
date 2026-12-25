use std::collections::BTreeSet;

use bitcoin::consensus::serialize;
use bitcoin::{OutPoint, ScriptBuf};

use super::bound_tests::{check_order, count};
use super::canonical::{heights, Selection};
use super::relations::Relations;
use crate::sync::fixtures::*;
use crate::*;

// One selection reads an input to check maturity, to find the parent and to claim the coin.
const MAX_READS_PER_INPUT: usize = 3;
const WIDTH: u32 = 1_000;
const CHILDREN: u64 = 300;

fn wide(tag: u8) -> Vec<OutPoint> {
    (0..WIDTH)
        .map(|n| OutPoint::new(prev(tag).txid, n))
        .collect()
}

fn quiet(tx: &VerifiedTx) -> StoredTx {
    StoredTx::pending(tx.clone(), false, false)
}

fn with_outputs(tx: &VerifiedTx, count: u32) -> VerifiedTx {
    let mut tx = tx.transaction().clone();
    tx.output = vec![tx.output[0].clone(); count as usize];
    verify_raw_tx(&serialize(&tx), None).unwrap()
}

// Each child outranks its parents and can never confirm.
fn children(inputs: &[OutPoint], script: &ScriptBuf) -> Vec<StoredTx> {
    (1..=CHILDREN)
        .map(|value| pending(payment(inputs, value, script.clone(), 0)))
        .collect()
}

fn check_work(batch: Vec<StoredTx>) -> WalletState {
    let inputs: usize = batch
        .iter()
        .map(|tx| tx.verified().transaction().input.len())
        .sum();
    let state = check_order(batch);
    let edges = Relations::new(&state.txs).unwrap();
    let confirmed = heights(&state.txs, &edges).unwrap();
    let (visits, reads) =
        count(|| Selection::choose(&state, &edges, &confirmed, &BTreeSet::new()).unwrap());
    let limit = MAX_READS_PER_INPUT * inputs;
    assert!(
        reads <= limit,
        "{inputs} inputs cost {reads} reads, limit {limit}"
    );
    // Each record comes off the stack twice, and once more for each child waiting for it.
    let limit = 2 * state.txs.len() + inputs;
    assert!(visits <= limit, "measured {visits} visits, limit {limit}");
    state
}

#[test]
fn i7_children_that_spend_an_input_of_their_wide_parent_read_it_once() {
    let script = own();
    let inputs = wide(1);
    let parent = payment(&inputs, 1_000, script.clone(), 0);
    let mut batch = children(&[inputs[inputs.len() - 1], first(&parent)], &script);
    batch.push(quiet(&parent));
    let state = check_work(batch);
    assert_eq!(state.balance().untrusted_pending_sats, 1_000);
    assert_eq!(state.utxos().len(), 1);
}

#[test]
fn i7_children_of_two_wide_rivals_read_each_parent_once() {
    let script = own();
    let left = wide(1);
    let mut right = wide(2);
    right.push(left[left.len() - 1]);
    let left = payment(&left, 1_000, script.clone(), 0);
    let right = payment(&right, 1_000, script.clone(), 0);
    let mut batch = children(&[first(&left), first(&right)], &script);
    batch.extend([quiet(&left), quiet(&right)]);
    let state = check_work(batch);
    let better = left.txid().max(right.txid());
    assert!(!state.transactions()[&better].conflicted);
    assert_eq!(state.balance().untrusted_pending_sats, 1_000);
}

#[test]
fn i7_a_parent_that_funds_many_inputs_is_walked_once() {
    let script = own();
    let parent = payment(&[prev(1)], 1, script.clone(), 0);
    let parent = with_outputs(&parent, WIDTH);
    let coins: Vec<_> = (0..WIDTH)
        .map(|n| OutPoint::new(parent.txid(), n))
        .collect();
    let middle = payment(&coins, 1_000, script.clone(), 0);
    let mut batch = children(&[prev(1), first(&middle)], &script);
    batch.extend([quiet(&parent), quiet(&middle)]);
    let state = check_work(batch);
    assert!(!state.transactions()[&middle.txid()].conflicted);
    assert_eq!(state.balance().untrusted_pending_sats, 1_000);
}

#[test]
fn i7_a_dense_pending_graph_is_walked_once() {
    const LAYERS: u32 = 60;
    let script = own();
    let mut coins = vec![prev(1)];
    let mut batch = Vec::new();
    for layer in 0..LAYERS {
        // Every transaction spends one output of each earlier transaction.
        let tx = payment(&coins, 1, script.clone(), 0);
        let tx = with_outputs(&tx, LAYERS);
        coins = coins[1..]
            .iter()
            .map(|op| OutPoint::new(op.txid, layer))
            .collect();
        coins.insert(0, OutPoint::new(prev(2).txid, layer));
        coins.push(OutPoint::new(tx.txid(), layer));
        batch.push(quiet(&tx));
    }
    let tip = *coins.last().unwrap();
    batch.extend(children(&[prev(1), tip], &script));
    let state = check_work(batch.clone());
    for tx in &batch[..LAYERS as usize] {
        assert!(!state.transactions()[&tx.verified().txid()].conflicted);
    }
}

#[test]
fn i7_a_restore_reads_each_input_a_fixed_number_of_times() {
    // Two graphs, two height passes, the index check, one selection and the relevance filter.
    const READS_PER_INPUT: usize = 10;
    let script = own();
    let inputs = wide(1);
    let parent = payment(&inputs, 1_000, script.clone(), 0);
    let mut batch = children(&[inputs[inputs.len() - 1], first(&parent)], &script);
    batch.push(quiet(&parent));
    let total = inputs.len() + 2 * CHILDREN as usize;
    let mut state = wallet();
    let (_, synced) = count(|| state.apply_sync_update(core(2, batch)).unwrap());
    let bytes = state.to_snapshot_bytes();
    let (_, restored) = count(|| WalletState::from_snapshot_bytes(&bytes, NET).unwrap());
    for reads in [synced, restored] {
        assert!(
            reads <= READS_PER_INPUT * total,
            "{total} inputs cost {reads}"
        );
    }
}

#[test]
fn i7_rival_parents_of_an_impossible_child_compete_by_rank() {
    let script = own();
    let parents: Vec<_> = [100, 90]
        .map(|value| payment(&[prev(1)], value, script.clone(), 0))
        .into();
    for strong in 0..parents.len() {
        for reversed in [false, true] {
            let mut coins: Vec<_> = parents.iter().map(first).collect();
            if reversed {
                coins.reverse();
            }
            let mut batch: Vec<_> = parents.iter().map(quiet).collect();
            batch[strong].source_trusted = true;
            batch.push(pending(payment(&coins, 50, script.clone(), 0)));
            let state = check_order(batch);
            let live: Vec<_> = state.utxos().keys().copied().collect();
            assert_eq!(live, [first(&parents[strong])]);
        }
    }
}

#[test]
fn i7_an_impossible_child_lends_its_rank_to_its_parent() {
    let script = own();
    let parent = payment(&[prev(1)], 100, script.clone(), 0);
    let rival = payment(&[prev(1)], 90, script.clone(), 0);
    let child = payment(&[first(&parent), prev(1)], 50, script, 0);
    let mut batch = vec![quiet(&parent), quiet(&rival), pending(child)];
    batch[1].source_trusted = true;
    // Alone, the rival outranks the parent.
    let alone = check_order(batch[..2].to_vec());
    assert!(alone.utxos().keys().eq([&first(&rival)]));
    let state = check_order(batch);
    assert!(state.utxos().keys().eq([&first(&parent)]));
}

#[test]
fn i7_an_ancestor_behind_a_lost_parent_keeps_its_own_rank() {
    let script = own();
    let funding = payment(&[prev(3)], 100, script.clone(), 0);
    let rival = payment(&[prev(3)], 90, script.clone(), 0);
    let winner = payment(&[prev(1)], 80, script.clone(), 0);
    let loser = payment(&[prev(1), first(&funding)], 70, script.clone(), 0);
    let child = payment(&[first(&winner), first(&loser)], 50, script, 0);
    let mut batch: Vec<_> = [&funding, &loser, &rival, &winner].map(quiet).into();
    batch[2].source_trusted = true;
    batch[3].source_trusted = true;
    batch.push(pending(child));
    let state = check_order(batch);
    let live: BTreeSet<_> = state.utxos().keys().copied().collect();
    assert_eq!(live, BTreeSet::from([first(&rival), first(&winner)]));
}
