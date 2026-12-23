use bitcoin::hashes::Hash;
use bitcoin::BlockHash;

use super::{
    CONFLICTED, CORE, DISPROVED, MAGIC, MAX_SNAPSHOT_BYTES, NO_INDEX, PENDING, SNAPSHOT_VERSION,
    SPV,
};
use crate::{AnchorProvenance, KeychainKind, StoredTx, WalletError, WalletState};

/// The counting pass uses the wire layout without allocating an oversized candidate.
#[derive(Default)]
struct Encoder {
    bytes: Option<Vec<u8>>,
    len: usize,
}

impl WalletState {
    /// Encodes the canonical snapshot for sealing by the store.
    pub fn to_snapshot_bytes(&self) -> Vec<u8> {
        let mut out = Encoder {
            bytes: Some(Vec::new()),
            len: 0,
        };
        out.wallet(self);
        out.bytes.expect("encoder in write mode")
    }

    pub(in crate::state) fn snapshot_len(&self) -> usize {
        let mut size = Encoder::default();
        size.wallet(self);
        size.len
    }

    pub(in crate::state) fn check_size(&self) -> Result<(), WalletError> {
        if self.snapshot_len() > MAX_SNAPSHOT_BYTES {
            return Err(WalletError::SnapshotFull);
        }
        Ok(())
    }
}

impl StoredTx {
    // The record count has fixed width; eviction accounts for any survivor status change.
    pub(in crate::state) fn snapshot_len(&self) -> usize {
        let mut size = Encoder::default();
        size.record(self);
        size.len
    }
}

impl Encoder {
    fn put(&mut self, bytes: &[u8]) {
        self.len += bytes.len();
        if let Some(out) = &mut self.bytes {
            out.extend_from_slice(bytes);
        }
    }

    fn field(&mut self, bytes: &[u8]) {
        self.put(&(bytes.len() as u32).to_le_bytes());
        self.put(bytes);
    }

    fn block(&mut self, height: u64, hash: BlockHash) {
        self.put(&height.to_le_bytes());
        self.put(hash.as_byte_array());
    }

    fn wallet(&mut self, state: &WalletState) {
        self.put(MAGIC);
        self.put(&SNAPSHOT_VERSION.to_le_bytes());
        self.field(state.network().as_str().as_bytes());
        let d = &state.derivation;
        self.field(d.descriptor().to_canonical_string().as_bytes());
        self.put(&state.birthday_height.to_le_bytes());
        self.put(&d.gap_limit().to_le_bytes());
        for branch in [KeychainKind::External, KeychainKind::Internal] {
            self.put(&d.highest_revealed(branch).unwrap_or(NO_INDEX).to_le_bytes());
            self.put(&d.highest_used(branch).unwrap_or(NO_INDEX).to_le_bytes());
        }
        self.block(state.tip.0, state.tip.1);
        self.chain(state);
        self.put(&(state.txs.len() as u32).to_le_bytes());
        for record in state.txs.values() {
            self.record(record);
        }
        if self.bytes.is_some() {
            self.field(state.labels.export_jsonl().as_bytes());
        } else {
            self.len += size_of::<u32>() + state.labels.export_len();
        }
    }

    fn chain(&mut self, state: &WalletState) {
        let cp = state.headers.checkpoint();
        self.block(cp.height(), cp.hash());
        self.put(&cp.bits().to_consensus().to_le_bytes());
        self.put(&cp.time().to_le_bytes());
        for time in cp.prior_times() {
            self.put(&time.to_le_bytes());
        }
        let end = state.headers.tip().0;
        self.put(&((end - cp.height()) as u32).to_le_bytes());
        for h in cp.height() + 1..=end {
            self.put(
                state
                    .headers
                    .header_bytes_at(h)
                    .expect("verified post-checkpoint header"),
            );
        }
    }

    fn record(&mut self, tx: &StoredTx) {
        #[cfg(test)]
        crate::state::bound_tests::visit(1);
        self.put(tx.verified.txid().as_byte_array());
        self.field(tx.verified.raw_bytes());
        let Some(anchor) = tx.anchor else {
            let flag = if tx.disproved { DISPROVED } else { 0 };
            if tx.server_conflicted {
                self.put(&[CONFLICTED | flag]);
            } else {
                self.put(&[
                    PENDING | flag,
                    u8::from(tx.active_mempool),
                    u8::from(tx.source_trusted),
                ]);
            }
            return;
        };
        match anchor.provenance {
            AnchorProvenance::CoreConfirmed => self.put(&[CORE]),
            AnchorProvenance::SpvVerified { tx_index } => {
                self.put(&[SPV]);
                self.put(&tx_index.to_le_bytes());
            }
        }
        self.block(anchor.height, anchor.block_hash);
    }
}
