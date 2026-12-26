use bitcoin::bip32::Xpub;
use bitcoin::{OutPoint, ScriptBuf};

use super::fixtures::*;
use super::tests_fault::{point, sweep, FaultWalletStore};
use crate::WalletError::*;
use crate::*;

const PERIOD: u64 = DIFFICULTY_INTERVAL;
const TIP: u64 = 3 * PERIOD;
const DEPTH: u64 = 1;
/// The first sync compacts the header chain up to this block.
const FLOOR: u64 = 2 * PERIOD;
/// Blocks between the two earlier checkpoints and the committed one.
const LOST_AT: u64 = PERIOD + 5;
const SPEND_AT: u64 = FLOOR - 1;
const RECENT_AT: u64 = TIP - 1;

const ACCOUNT: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

/// A wallet with a new address for each payment.
fn ranged(checkpoint: Checkpoint) -> WalletState {
    let mut account: Xpub = ACCOUNT.parse().unwrap();
    account.network = bitcoin::NetworkKind::Test;
    let desc = WalletDescriptor::parse(&format!("tr({account}/<0;1>/*)"), NET).unwrap();
    WalletState::new(DerivationState::new(desc, 2).unwrap(), 1, checkpoint).unwrap()
}

/// Pays the external address at `index`.
fn paid(inputs: &[OutPoint], value: u64, index: u32) -> VerifiedTx {
    let state = ranged(Checkpoint::genesis(NET));
    let script = state.derivation().script_at(KeychainKind::External, index);
    payment(inputs, value, script.unwrap(), 0)
}

/// A wallet that never saw `lost`, a payment to the co-signer's next address. It knows the spend.
struct Case {
    full: HeaderChain,
    lost: [VerifiedTx; 2],
    state: WalletState,
}

impl Case {
    fn new() -> Self {
        let foreign = payment(&[prev(9)], 1, ScriptBuf::new(), 0);
        let lost = [foreign, paid(&[prev(8)], 100, 1)];
        let known = |tx: VerifiedTx| [payment(&[prev(7)], 1, ScriptBuf::new(), 0), tx];
        let spend = known(paid(&[first(&lost[1])], 90, 0));
        let recent = known(paid(&[prev(1)], 100, 0));
        let blocks: [(u64, &[_]); 3] = [(LOST_AT, &lost), (SPEND_AT, &spend), (RECENT_AT, &recent)];
        let full = chain_of(TIP + 1, 1, &blocks);
        let mut headers = full.clone();
        headers.truncate(TIP);
        let mut txs = vec![
            pending(paid(&[prev(2)], 100, 0)),
            StoredTx::conflicted(paid(&[prev(3)], 100, 0)),
        ];
        for (height, block) in [(SPEND_AT, &spend), (RECENT_AT, &recent)] {
            let proof = spv(&headers, height, block, 1);
            txs.push(StoredTx::spv_confirmed(block[1].clone(), &proof, &headers).unwrap());
        }
        let mut state = ranged(Checkpoint::genesis(NET));
        state
            .apply_sync_update(SyncUpdate::headers(headers, DEPTH, txs))
            .unwrap();
        let mut labels = state.labels().clone();
        labels
            .set_output_spendable(first(&recent[1]), false)
            .unwrap();
        let id = lost[1].txid().to_string();
        labels.set_label(Bip329Type::Tx, &id, None, "rent").unwrap();
        state.replace_labels(labels).unwrap();
        assert_eq!(state.header_chain().checkpoint().height(), FLOOR);
        Self { full, lost, state }
    }

    /// The header chain that an adapter rebuilds from an earlier checkpoint.
    fn rebuilt(&self, start: u64, tip: u64) -> HeaderChain {
        let mut chain = match start {
            0 => self.full.clone(),
            _ => chain_from(&self.full, start),
        };
        chain.truncate(tip);
        chain
    }

    fn found(&self, chain: &HeaderChain) -> StoredTx {
        let proof = spv(&self.full, LOST_AT, &self.lost, 1);
        StoredTx::spv_confirmed(self.lost[1].clone(), &proof, chain).unwrap()
    }

    fn rescan(&self, start: u64) -> SyncUpdate {
        let chain = self.rebuilt(start, TIP);
        let found = self.found(&chain);
        SyncUpdate::rescan(chain, DEPTH, vec![found])
    }
}

fn refuse(state: &WalletState, update: SyncUpdate, error: WalletError) {
    let mut live = state.clone();
    assert_eq!(live.apply_sync_update(update), Err(error));
    assert_eq!(live.to_snapshot_bytes(), state.to_snapshot_bytes());
    assert_eq!(live.balance(), state.balance());
}

#[test]
fn only_a_rescan_finds_a_payment_below_the_checkpoint_and_it_keeps_the_rest() {
    let case = Case::new();
    let old = &case.state;
    let lost = &case.lost[1];
    let current = old.header_chain().clone();
    let found = case.found(&case.full);
    let plain = SyncUpdate::headers(current, DEPTH, vec![found.clone()]);
    refuse(old, plain, InvalidTransaction);
    let earlier = SyncUpdate::headers(case.rebuilt(0, TIP), DEPTH, vec![found.clone()]);
    refuse(old, earlier, InvalidCheckpoint);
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
        txs.insert(lost.txid(), found.clone());
        assert_eq!(state.txs(), &txs);
        let used = |s: &WalletState| s.derivation().highest_used(KeychainKind::External);
        assert_eq!((used(old), used(&state)), (Some(0), Some(1)));
        // The spend was a receipt until its funding turned up.
        assert_eq!(state.balance(), old.balance());
        let history = state.transactions();
        assert_eq!(history[&lost.txid()].received_sats, 100);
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
    let before = case.state.to_snapshot_bytes();
    let mut done = case.state.clone();
    done.apply_sync_update(case.rescan(0)).unwrap();
    let after = done.to_snapshot_bytes();
    let run = |(live, store): &mut (WalletState, FaultWalletStore)| {
        let update = point("rpc.rescan", (), || Ok(case.rescan(0)))?;
        let mut next = live.clone();
        point("apply_sync_update", (), || {
            next.apply_sync_update(update).map_err(|_| ())
        })?;
        store.save(&next)?;
        *live = next;
        Ok::<_, ()>(())
    };
    let setup = || (case.state.clone(), FaultWalletStore(Some(before.clone())));
    sweep(setup, run, |(mut live, mut store), crash, label| {
        assert_eq!(live.to_snapshot_bytes(), before);
        let saved = store.load().unwrap().unwrap();
        let committed = crash && label == "store.save";
        assert_eq!(saved, if committed { &after[..] } else { &before[..] });
        if crash {
            live = WalletState::from_snapshot_bytes(&saved, NET).unwrap();
        }
        let mut again = (live, store);
        run(&mut again).unwrap();
        assert_eq!(roundtrip(&again.0).to_snapshot_bytes(), after);
        assert_eq!(again.1.load().unwrap().unwrap(), after);
    });
}
