//! An explicit rescan brings the headers back to an earlier checkpoint for one commit.

use super::index::Blocks;
use crate::{HeaderChain, WalletError, WalletState};

impl WalletState {
    /// Requires that `chain` starts earlier and passes the committed checkpoint and tip.
    /// The batch is then checked from the start of `chain`.
    ///
    /// The committed checkpoint allows only one history below it. A stored confirmation that
    /// contradicts `chain` is therefore wrong, and it loses its block as after a fork.
    pub(super) fn stage_rescan(&mut self, chain: &HeaderChain) -> Result<(), WalletError> {
        let (start, committed) = (chain.checkpoint(), self.headers.checkpoint());
        if start.network() != self.network() {
            return Err(WalletError::WrongNetwork);
        }
        if start.height() >= committed.height() {
            return Err(WalletError::InvalidCheckpoint);
        }
        if chain.hash_at(self.tip.0) != Some(self.tip.1) {
            return Err(WalletError::InsufficientChainWork);
        }
        if chain.hash_at(committed.height()) != Some(committed.hash()) {
            return Err(WalletError::BrokenHeaderChain);
        }
        self.tip = chain.tip();
        self.headers = chain.clone();
        let blocks = Blocks::from_chain(self)?;
        self.disconnect_where(|a| !blocks.allow(chain.tip().0, (a.height, a.block_hash)));
        Ok(())
    }
}
