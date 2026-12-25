//! Synchronize a watch-only wallet with a trusted Bitcoin Core node.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod backend;
mod classify;
mod convert;
mod error;
mod limits;
mod prepare;
mod scan;
#[cfg(test)]
mod tests;

pub use backend::CoreBackend;
pub use error::SyncError;
pub use limits::*;

use error::inconsistent;
use ofw_core_rpc::{ChainInfo, CoreRpcError};
use ofw_wallet::{SyncReport, WalletNetwork, WalletState, WalletStore};

/// Ephemeral progress for exactly one network, canonical descriptor and birthday.
#[derive(Default)]
pub struct CoreSession {
    wallet_ready: bool,
    raw_cache: std::collections::BTreeMap<bitcoin::Txid, ofw_wallet::VerifiedTx>,
    imported_range_end: Option<u32>,
    pending_rescan_from: Option<u64>,
    pending_clamped_from: Option<u64>,
    pruned_horizon: Option<u64>,
    bound_wallet: Option<(WalletNetwork, String, u64)>,
}

impl CoreSession {
    fn bind(&mut self, w: &WalletState) {
        let key = (
            w.network(),
            w.derivation().descriptor().to_canonical_string(),
            w.birthday_height(),
        );
        if self.bound_wallet.as_ref() != Some(&key) {
            *self = Self {
                bound_wallet: Some(key),
                ..Self::default()
            };
        }
    }
}

/// A trusted backend and its wallet-bound session.
pub struct CoreSync<B: CoreBackend> {
    backend: B,
    session: CoreSession,
}

impl<B: CoreBackend> CoreSync<B> {
    /// Start with no cached observations.
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            session: CoreSession::default(),
        }
    }

    /// Run a bounded synchronization attempt.
    pub fn sync<S: WalletStore>(
        &mut self,
        wallet: &mut WalletState,
        _store: &mut S,
        limits: &CoreLimits,
    ) -> Result<SyncReport, SyncError> {
        self.session.bind(wallet);
        let mut calls = Calls::new(&mut self.backend, wallet, *limits);
        calls.scan(&mut self.session, wallet)?.classify(wallet)?;
        Err(SyncError::SyncIncomplete)
    }
}

struct Calls<'a, B> {
    backend: &'a mut B,
    left: CoreLimits,
    name: String,
}

impl<'a, B: CoreBackend> Calls<'a, B> {
    fn new(backend: &'a mut B, w: &WalletState, left: CoreLimits) -> Self {
        use bitcoin::hashes::{sha256, Hash};
        let key = format!(
            "{}:{}:{}",
            w.network(),
            w.birthday_height(),
            w.derivation().descriptor().to_canonical_string()
        );
        let name = sha256::Hash::hash(key.as_bytes()).to_string();
        Self {
            backend,
            left,
            name,
        }
    }
    fn call<T>(
        &mut self,
        f: impl FnOnce(&mut B) -> Result<T, CoreRpcError>,
    ) -> Result<T, SyncError> {
        let calls = &mut self.left.max_rpc_calls_per_sync;
        *calls = calls.checked_sub(1).ok_or(SyncError::SyncIncomplete)?;
        Ok(f(self.backend)?)
    }

    fn precheck(&mut self, w: &WalletState) -> Result<ChainInfo, SyncError> {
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
        // The wallet engine cannot yet apply a lower or equal-height Core fork.
        let (height, hash) = w.tip();
        if info.blocks < height
            || (info.blocks == height && convert::hash(info.best_block_hash) != hash)
        {
            return Err(SyncError::InsufficientChainWork);
        }
        Ok(info)
    }
}
