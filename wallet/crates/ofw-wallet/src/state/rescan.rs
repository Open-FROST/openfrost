//! An explicit rescan brings the headers back to an earlier checkpoint for one commit.

use crate::{HeaderChain, WalletError, WalletState};

impl WalletState {
    /// Requires that `chain` starts earlier and passes the committed checkpoint and tip.
    /// The batch is then checked from the start of `chain`.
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
        self.headers = HeaderChain::new(start);
        Ok(())
    }
}
