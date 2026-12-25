use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, ScriptBuf, Txid};

use crate::sync::fixtures::*;
use crate::*;

const SEEDS: u64 = 2_000;
const MAX_RECORDS: usize = 40;
const INPUT_POOL: usize = 8;
const INITIAL_VALUE: u64 = 1_000;
const TIP: u64 = 3;
const RESERVED: usize = 3;
const PRESSURE_BYTES: usize = 512;
const REPEATS: usize = 3;

pub(super) struct SplitMix64(pub(super) u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        const FIRST: u64 = 0xbf58476d1ce4e5b9;
        const SECOND: u64 = 0x94d049bb133111eb;
        self.0 = self.0.wrapping_add(STEP);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(FIRST);
        x = (x ^ (x >> 27)).wrapping_mul(SECOND);
        x ^ (x >> 31)
    }

    pub(super) fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffle(&mut self, entries: &mut [StoredTx]) {
        for end in (1..entries.len()).rev() {
            entries.swap(end, self.pick(end + 1));
        }
    }

    fn inputs(&mut self, pool: &[OutPoint]) -> Vec<OutPoint> {
        let mut inputs = vec![pool[self.pick(pool.len())]];
        let other = pool[self.pick(pool.len())];
        if self.pick(3) == 0 && other != inputs[0] {
            inputs.push(other);
        }
        inputs
    }
}

struct Case {
    entries: Vec<StoredTx>,
    bad: VerifiedTx,
    winner: Txid,
    loser: Txid,
}

impl Case {
    fn new(rng: &mut SplitMix64, script: &ScriptBuf) -> Self {
        // Four reserved outpoints cover disproof and both eviction forms on every seed.
        let receipt = |tag| payment(&[prev(tag)], INITIAL_VALUE, script.clone(), 0);
        let parent = receipt(1);
        let bad = payment(&[OutPoint::new(parent.txid(), 1)], 1, script.clone(), 0);
        let winner = receipt(2);
        let loser = receipt(3);
        let mut entries = vec![
            pending(parent),
            pending(winner.clone()),
            StoredTx::conflicted(loser.clone()),
        ];
        let mut pool: Vec<_> = (4..=7).map(prev).collect();
        let n = 1 + rng.pick(MAX_RECORDS - entries.len() - 1);
        for index in 0..n {
            let inputs = rng.inputs(&pool);
            let tx = payment(&inputs, INITIAL_VALUE - index as u64, script.clone(), 0);
            if pool.len() < INPUT_POOL && rng.pick(2) == 0 {
                pool.push(first(&tx));
            }
            entries.push(status(rng, tx));
        }
        anchor_sample(rng, &mut entries[RESERVED..]);
        Self {
            entries,
            bad,
            winner: winner.txid(),
            loser: loser.txid(),
        }
    }

    fn start(&self, template: &WalletState) -> WalletState {
        let mut state = template.clone();
        state
            .apply_sync_update(core(TIP, vec![pending(self.bad.clone())]))
            .unwrap();
        state
    }

    fn compare_orders(
        &self,
        template: &WalletState,
        rng: &mut SplitMix64,
        seed: u64,
    ) -> WalletState {
        let mut together = self.start(template);
        together
            .apply_sync_update(core(TIP, self.entries.clone()))
            .unwrap();
        let mut split = self.start(template);
        let mut shuffled = self.entries.clone();
        rng.shuffle(&mut shuffled);
        let tail = shuffled.split_off(rng.pick(shuffled.len()));
        for batch in [shuffled, tail] {
            split.apply_sync_update(core(TIP, batch)).unwrap();
        }
        assert_eq!(split.txs(), together.txs(), "seed {seed}");
        assert_eq!(split.transactions(), together.transactions(), "seed {seed}");
        assert_eq!(canonical(&split), reference(&split), "seed {seed}");
        roundtrip(&split)
    }

    fn replay(&self, mut state: WalletState, rng: &mut SplitMix64, seed: u64) {
        let before = state.txs().clone();
        for step in 0..REPEATS {
            let claim = StoredTx::pending(self.bad.clone(), rng.pick(2) == 0, rng.pick(2) == 0);
            let mut update = core(TIP, vec![claim]);
            if step == 0 {
                update.max_untrusted_bytes = rng.pick(PRESSURE_BYTES);
            } else {
                update.max_untrusted_bytes = 0;
            }
            update.broadcast_txids.insert(self.bad.txid());
            check_warning(&mut state, update, seed);
            state = roundtrip(&state);
            assert!(state.txs()[&self.bad.txid()].disproved(), "seed {seed}");
            let bad = state.transactions()[&self.bad.txid()];
            assert!(bad.conflicted, "seed {seed}");
            for (id, record) in state.txs() {
                if *id != self.bad.txid() {
                    assert_eq!(record, &before[id], "seed {seed}, step {step}");
                }
            }
            let expected = reference(&state);
            assert_eq!(canonical(&state), expected, "seed {seed}, step {step}");
        }
        assert!(!state.txs().contains_key(&self.winner));
        assert!(!state.txs().contains_key(&self.loser));
    }
}

fn check_warning(state: &mut WalletState, update: SyncUpdate, seed: u64) {
    let old = state.txs().len();
    let report = state.apply_sync_update(update).unwrap();
    let count = old - state.txs().len();
    let warning = (count > 0).then_some(SyncWarning::EvictedUntrusted { count });
    assert!(report.warnings.into_iter().eq(warning), "seed {seed}");
}

fn anchor_sample(rng: &mut SplitMix64, entries: &mut [StoredTx]) {
    let records = entries
        .iter()
        .map(|t| (t.verified().txid(), t.clone()))
        .collect();
    let mut live = BTreeSet::new();
    let mut spent = BTreeSet::new();
    let mut height = 1;
    // Generation visits parents first. Anchor only consistent packages and
    // advance heights monotonically so every chosen chain is possible.
    for entry in entries {
        if rng.pick(4) != 0 {
            continue;
        }
        let mut trial = spent.clone();
        let mut next = live.clone();
        if include(entry, &records, &mut trial, &mut next) {
            (spent, live) = (trial, next);
            height = height.max(1 + rng.pick(TIP as usize) as u64);
            *entry = confirmed(entry.verified().clone(), height);
        }
    }
}

fn status(rng: &mut SplitMix64, tx: VerifiedTx) -> StoredTx {
    if rng.pick(6) == 0 {
        StoredTx::conflicted(tx)
    } else {
        StoredTx::pending(tx, rng.pick(2) == 0, rng.pick(2) == 0)
    }
}

fn canonical(state: &WalletState) -> BTreeSet<Txid> {
    let live: BTreeSet<_> = state
        .transactions()
        .iter()
        .filter_map(|(&id, s)| (!s.conflicted).then_some(id))
        .collect();
    let mut spent = BTreeSet::new();
    for id in &live {
        for input in &state.txs()[id].verified().transaction().input {
            let op = input.previous_output;
            assert!(spent.insert(op));
            assert!(!state.txs().contains_key(&op.txid) || live.contains(&op.txid));
        }
    }
    live
}

fn rank(t: &StoredTx) -> (bool, bool, bool, Txid) {
    (
        t.anchor().is_some(),
        t.active_mempool(),
        t.source_trusted(),
        t.verified().txid(),
    )
}

// Recompute every loss from the live set alone, without the resolver's relations.
fn reference(state: &WalletState) -> BTreeSet<Txid> {
    let mut ranked: Vec<_> = state.txs().values().collect();
    ranked.sort_by_key(|t| rank(t));
    let mut live = BTreeSet::new();
    for tx in ranked.into_iter().rev() {
        decide(tx, state.txs(), &mut live);
    }
    live
}

fn decide(tx: &StoredTx, records: &BTreeMap<Txid, StoredTx>, live: &mut BTreeSet<Txid>) {
    if lost(tx, records, live) {
        return;
    }
    let mut parents: Vec<_> = parents(tx, records).collect();
    parents.sort_by_key(|t| rank(t));
    for parent in parents.into_iter().rev() {
        decide(parent, records, live);
    }
    if !lost(tx, records, live) {
        live.insert(tx.verified().txid());
    }
}

fn lost(tx: &StoredTx, records: &BTreeMap<Txid, StoredTx>, live: &BTreeSet<Txid>) -> bool {
    let id = tx.verified().txid();
    let spends = |other: &StoredTx, op| {
        let inputs = &other.verified().transaction().input;
        inputs.iter().any(|input| input.previous_output == op)
    };
    let rival = |op| live.iter().any(|w| *w != id && spends(&records[w], op));
    let inputs = &tx.verified().transaction().input;
    !live.contains(&id)
        && (tx.disproved()
            || tx.server_conflicted()
            || inputs.iter().any(|input| rival(input.previous_output))
            || parents(tx, records).any(|parent| lost(parent, records, live)))
}

fn parents<'a>(
    tx: &'a StoredTx,
    records: &'a BTreeMap<Txid, StoredTx>,
) -> impl Iterator<Item = &'a StoredTx> {
    let inputs = &tx.verified().transaction().input;
    inputs
        .iter()
        .filter_map(|input| records.get(&input.previous_output.txid))
}

fn include(
    tx: &StoredTx,
    records: &BTreeMap<Txid, StoredTx>,
    spent: &mut BTreeSet<OutPoint>,
    live: &mut BTreeSet<Txid>,
) -> bool {
    if !live.insert(tx.verified().txid()) {
        return true;
    }
    !tx.disproved()
        && !tx.server_conflicted()
        && tx.verified().transaction().input.iter().all(|input| {
            let op = input.previous_output;
            spent.insert(op)
                && records
                    .get(&op.txid)
                    .is_none_or(|p| include(p, records, spent, live))
        })
}

#[test]
fn seeded_wallet_stores_recompute_canonical_decisions() {
    let template = wallet();
    let script = own();
    for seed in 0..SEEDS {
        let mut rng = SplitMix64(seed);
        let case = Case::new(&mut rng, &script);
        let state = case.compare_orders(&template, &mut rng, seed);
        case.replay(state, &mut rng, seed);
    }
}
