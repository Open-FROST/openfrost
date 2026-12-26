//! Active block hashes are valid only for one attempt at one Core tip.

use crate::{convert, inconsistent, Calls, CoreBackend, CoreSession, SyncError};
use bitcoin::BlockHash;
use ofw_core_rpc::ChainInfo;
use ofw_wallet::WalletState;
use std::collections::BTreeMap;

pub(crate) type Block = (u64, BlockHash);

pub(crate) struct ActiveChain {
    pub tip: Block,
    pub fork: Option<u64>,
    hashes: BTreeMap<u64, BlockHash>,
}

fn known_blocks(w: &WalletState) -> Result<BTreeMap<u64, BlockHash>, SyncError> {
    let headers = w.header_chain();
    let mut blocks = BTreeMap::from([w.tip()]);
    for h in headers.checkpoint().height()..=headers.tip().0 {
        blocks.insert(h, headers.hash_at(h).ok_or_else(inconsistent)?);
    }
    // The wallet already enforces a single block per height across all three sources.
    for anchor in w.txs().values().filter_map(|tx| tx.anchor()) {
        blocks.insert(anchor.height, anchor.block_hash);
    }
    Ok(blocks)
}

impl<B: CoreBackend> Calls<'_, B> {
    pub(crate) fn precheck(&mut self, w: &WalletState) -> Result<ChainInfo, SyncError> {
        let cp = w.header_chain().checkpoint();
        let network = convert::network(w.network());
        let info = self.call(|b| b.get_blockchain_info(network))?;
        if info.initial_block_download
            || info.blocks == u64::MAX
            || info.chain != network
            || info.pruned != info.prune_height.is_some()
            || info.prune_height.is_some_and(|h| h > info.blocks)
        {
            return Err(inconsistent());
        }
        if info.blocks < cp.height()
            || convert::hash(self.call(|b| b.get_block_hash(cp.height()))?) != cp.hash()
            || (info.blocks == cp.height() && convert::hash(info.best_block_hash) != cp.hash())
        {
            return Err(SyncError::ReorgBelowCheckpoint);
        }
        Ok(info)
    }

    pub(crate) fn active_chain(
        &mut self,
        w: &WalletState,
        s: &CoreSession,
        info: &ChainInfo,
    ) -> Result<ActiveChain, SyncError> {
        let tip = (info.blocks, convert::hash(info.best_block_hash));
        let cp = w.header_chain().checkpoint();
        let mut active = ActiveChain {
            tip,
            fork: None,
            // C1 already checked this hash before reading the rest of the chain.
            hashes: BTreeMap::from([(cp.height(), cp.hash())]),
        };
        let common = active.highest_match(self, w)?;
        if common < w.tip().0 {
            if tip.0 <= w.tip().0 && s.last_tip != Some(w.tip()) {
                return Err(SyncError::InsufficientChainWork);
            }
            active.fork = Some(common);
        }
        // A fresh payment at the node tip already has a hash from getblockchaininfo.
        active.hashes.insert(tip.0, tip.1);
        Ok(active)
    }
}

impl ActiveChain {
    fn highest_match<B: CoreBackend>(
        &mut self,
        calls: &mut Calls<'_, B>,
        w: &WalletState,
    ) -> Result<u64, SyncError> {
        let checkpoint = w.header_chain().checkpoint().height();
        let mut common = checkpoint;
        let mut mismatch = false;
        // Sparse anchors need not form a single linked chain. Binary search could
        // miss a match above a mismatch. Check each reachable height exactly once.
        for (&height, &known) in known_blocks(w)?.range(..=self.tip.0) {
            let active = self.hash_at(calls, height)?;
            if active != known {
                if height <= checkpoint {
                    return Err(SyncError::ReorgBelowCheckpoint);
                }
                mismatch = true;
            } else if mismatch {
                // No update may change a block below the highest match.
                return Err(inconsistent());
            } else {
                common = height;
            }
        }
        Ok(common)
    }

    pub(crate) fn hash_at<B: CoreBackend>(
        &mut self,
        calls: &mut Calls<'_, B>,
        height: u64,
    ) -> Result<BlockHash, SyncError> {
        if let Some(&hash) = self.hashes.get(&height) {
            return Ok(hash);
        }
        let hash = convert::hash(calls.call(|b| b.get_block_hash(height))?);
        if height == self.tip.0 && hash != self.tip.1 {
            return Err(inconsistent());
        }
        self.hashes.insert(height, hash);
        Ok(hash)
    }
}
