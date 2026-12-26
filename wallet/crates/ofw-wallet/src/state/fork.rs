//! Core forks. Core proves the active chain, so the wallet only checks what it already knows.

use bitcoin::BlockHash;

use super::index::Blocks;
use crate::{SyncUpdate, WalletError, WalletState};

impl WalletState {
    /// Clears every block above `common` once the new branch agrees with the known blocks.
    pub(super) fn stage_core_fork(
        &mut self,
        update: &SyncUpdate,
        common: u64,
    ) -> Result<(), WalletError> {
        if common < self.headers.checkpoint().height() {
            return Err(WalletError::ReorgBelowCheckpoint);
        }
        if common > self.tip.0.min(update.tip.0) {
            return Err(WalletError::BrokenHeaderChain);
        }
        let known = self.known_blocks()?;
        if !known.allow(common, update.tip) {
            return Err(WalletError::BrokenHeaderChain);
        }
        let mut anchors = update.txs.iter().filter_map(|tx| tx.anchor);
        if !anchors.all(|a| known.allow(common, (a.height, a.block_hash))) {
            return Err(WalletError::InvalidTransaction);
        }
        self.headers.truncate(common);
        self.clear_disconnected(common);
        Ok(())
    }

    /// Collects the tip, the retained headers and the blocks of all stored confirmations.
    fn known_blocks(&self) -> Result<Blocks, WalletError> {
        let mut blocks = Blocks::from_chain(self)?;
        for anchor in self.txs.values().filter_map(|tx| tx.anchor) {
            if !blocks.record(anchor.height, anchor.block_hash) {
                return Err(WalletError::InvalidSnapshot);
            }
        }
        Ok(blocks)
    }
}

impl Blocks {
    /// A shared block keeps its height and hash. No lost or moved block can be on the new branch.
    pub(super) fn allow(&self, common: u64, (height, hash): (u64, BlockHash)) -> bool {
        let known_height = self.by_hash.get(&hash);
        if height > common {
            return known_height.is_none();
        }
        known_height.is_none_or(|&h| h == height)
            && self.by_height.get(&height).is_none_or(|&h| h == hash)
    }
}
