//! One wallet with a compacted chain and an earlier block that it never saw.

use bitcoin::bip32::Xpub;
use bitcoin::{OutPoint, ScriptBuf};

use super::fixtures::*;
use super::tests_fault::{point, sweep, FaultWalletStore};
use crate::*;

pub(super) const PERIOD: u64 = DIFFICULTY_INTERVAL;
pub(super) const TIP: u64 = 3 * PERIOD;
pub(super) const DEPTH: u64 = 1;
/// The first sync compacts the header chain up to this block.
pub(super) const FLOOR: u64 = 2 * PERIOD;
/// Blocks between the two earlier checkpoints and the committed one.
pub(super) const LOST_AT: u64 = PERIOD + 5;
const SPEND_AT: u64 = FLOOR - 2;
const RECENT_AT: u64 = TIP - 1;

const ACCOUNT: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

/// A wallet with a new address for each payment.
pub(super) fn ranged(checkpoint: Checkpoint) -> WalletState {
    let mut account: Xpub = ACCOUNT.parse().unwrap();
    account.network = bitcoin::NetworkKind::Test;
    let desc = WalletDescriptor::parse(&format!("tr({account}/<0;1>/*)"), NET).unwrap();
    WalletState::new(DerivationState::new(desc, 2).unwrap(), 1, checkpoint).unwrap()
}

/// Pays the external address at `index`.
pub(super) fn paid(inputs: &[OutPoint], value: u64, index: u32) -> VerifiedTx {
    let state = ranged(Checkpoint::genesis(NET));
    let script = state.derivation().script_at(KeychainKind::External, index);
    payment(inputs, value, script.unwrap(), 0)
}

/// A payment that stays unconfirmed.
pub(super) fn waiting() -> VerifiedTx {
    paid(&[prev(2)], 100, 0)
}

fn label(state: &mut WalletState, frozen: OutPoint, named: &VerifiedTx) {
    let mut labels = state.labels().clone();
    labels.set_output_spendable(frozen, false).unwrap();
    let id = named.txid().to_string();
    labels.set_label(Bip329Type::Tx, &id, None, "rent").unwrap();
    state.replace_labels(labels).unwrap();
}

/// A wallet that never saw the block `lost`. The block holds a reward, a payment whose spend the
/// wallet knows and another payment. Both pay the co-signer's next address.
pub(super) struct Case {
    pub(super) full: HeaderChain,
    pub(super) lost: [VerifiedTx; 3],
    pub(super) state: WalletState,
}

impl Case {
    pub(super) fn new() -> Self {
        let lost = [
            paid(&[OutPoint::null()], 50, 0),
            paid(&[prev(8)], 100, 1),
            paid(&[prev(6)], 100, 1),
        ];
        let known = |tx: VerifiedTx| [payment(&[prev(7)], 1, ScriptBuf::new(), 0), tx];
        let spend = known(paid(&[first(&lost[1])], 90, 0));
        let recent = known(paid(&[prev(1)], 100, 0));
        let blocks: [(u64, &[_]); 3] = [(LOST_AT, &lost), (SPEND_AT, &spend), (RECENT_AT, &recent)];
        let full = chain_of(TIP + 1, 1, &blocks);
        let mut headers = full.clone();
        headers.truncate(TIP);
        let mut txs = vec![
            pending(waiting()),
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
        label(&mut state, first(&recent[1]), &lost[1]);
        assert_eq!(state.header_chain().checkpoint().height(), FLOOR);
        Self { full, lost, state }
    }

    /// The header chain that an adapter rebuilds from an earlier checkpoint.
    pub(super) fn rebuilt(&self, start: u64, tip: u64) -> HeaderChain {
        let mut chain = match start {
            0 => self.full.clone(),
            _ => chain_from(&self.full, start),
        };
        chain.truncate(tip);
        chain
    }

    pub(super) fn found(&self, chain: &HeaderChain) -> StoredTx {
        self.proved(1, chain)
    }

    /// Proves one transaction of the lost block.
    pub(super) fn proved(&self, index: usize, chain: &HeaderChain) -> StoredTx {
        let proof = spv(&self.full, LOST_AT, &self.lost, index);
        StoredTx::spv_confirmed(self.lost[index].clone(), &proof, chain).unwrap()
    }

    pub(super) fn rescan(&self, start: u64) -> SyncUpdate {
        let chain = self.rebuilt(start, TIP);
        let found = self.found(&chain);
        SyncUpdate::rescan(chain, DEPTH, vec![found])
    }
}

pub(super) fn refuse(state: &WalletState, update: SyncUpdate, error: WalletError) {
    let mut live = state.clone();
    assert_eq!(live.apply_sync_update(update), Err(error));
    assert_eq!(live.to_snapshot_bytes(), state.to_snapshot_bytes());
    assert_eq!(live.balance(), state.balance());
}

/// Stops a rescan before and after each step. The saved wallet is always the old or the new one.
pub(super) fn sweep_faults(state: &WalletState, update: impl Fn() -> SyncUpdate) {
    let before = state.to_snapshot_bytes();
    let mut done = state.clone();
    done.apply_sync_update(update()).unwrap();
    let after = done.to_snapshot_bytes();
    let run = |live: &mut (WalletState, FaultWalletStore)| rescan_and_save(live, &update);
    let setup = || (state.clone(), FaultWalletStore(Some(before.clone())));
    sweep(setup, run, |(mut live, mut store), crash, step| {
        assert_eq!(live.to_snapshot_bytes(), before);
        let saved = store.load().unwrap().unwrap();
        let committed = crash && step == "store.save";
        assert_eq!(saved, if committed { &after[..] } else { &before[..] });
        if crash {
            live = WalletState::from_snapshot_bytes(&saved, NET).unwrap();
        }
        // A crash after the save already committed the rescan, so running it again changes nothing.
        let mut again = (live, store);
        run(&mut again).unwrap();
        assert_eq!(roundtrip(&again.0).to_snapshot_bytes(), after);
        assert_eq!(again.1.load().unwrap().unwrap(), after);
    });
}

fn rescan_and_save(
    (live, store): &mut (WalletState, FaultWalletStore),
    update: impl Fn() -> SyncUpdate,
) -> Result<(), ()> {
    let update = point("rpc.rescan", (), || Ok(update()))?;
    let mut next = live.clone();
    point("apply_sync_update", (), || {
        next.apply_sync_update(update).map_err(|_| ())
    })?;
    store.save(&next)?;
    *live = next;
    Ok(())
}
