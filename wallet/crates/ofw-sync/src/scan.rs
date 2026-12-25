//! Discard a mixed-tip round, keeping one call and byte budget across all attempts.

use bitcoin::{BlockHash, OutPoint, Txid};
use ofw_core_rpc::{ChainInfo, CoreRpcError, CoreUtxo, WalletTxEntry, WalletTxRaw};
use ofw_wallet::{verify_raw_tx, VerifiedTx, WalletState};
use std::collections::{BTreeMap, BTreeSet};

use super::{convert, inconsistent, prepare, Calls, CoreBackend, CoreSession, SyncError};
use crate::classify::Status;

type Block = (u64, BlockHash);
pub(crate) struct Observed {
    pub verified: VerifiedTx,
    pub status: Status,
    pub anchor: Option<Block>,
}

pub(crate) struct Round {
    pub tip: Block,
    pub transactions: BTreeMap<Txid, Observed>,
    pub unspent: BTreeSet<OutPoint>,
}

#[derive(Default)]
struct History {
    entries: Vec<WalletTxEntry>,
    outputs: Vec<CoreUtxo>,
}

impl<B: CoreBackend> Calls<'_, B> {
    pub(crate) fn scan(
        &mut self,
        s: &mut CoreSession,
        w: &WalletState,
    ) -> Result<Round, SyncError> {
        let mut end = prepare::required_end(w, [])?;
        while self.left.max_scan_attempts > 0 {
            let chain = self.precheck(w)?;
            self.prepare(s, w, &chain, end)?;
            let result = self.read_round(s, w, &chain);
            // A tip change can also show up first as an inconsistent confirmation count.
            if matches!(
                result,
                Err(SyncError::BackendFailed(CoreRpcError::InvalidResponse)) | Ok(_)
            ) {
                let after = self.call(|b| b.get_blockchain_info(chain.chain))?;
                if after != chain {
                    self.left.max_scan_attempts -= 1;
                    continue;
                }
            }
            let round = result?;
            end = prepare::required_end(w, round.transactions.values().map(|tx| &tx.verified))?;
            if s.imported_range_end.is_some_and(|covered| covered >= end) {
                return Ok(round);
            }
        }
        Err(SyncError::SyncIncomplete)
    }

    fn read_round(
        &mut self,
        s: &CoreSession,
        w: &WalletState,
        chain: &ChainInfo,
    ) -> Result<Round, SyncError> {
        let name = self.name.clone();
        let mut round = Round::new(chain);
        let history = self.history(&mut round)?;
        for (id, items) in history {
            let raw = self.call(|b| b.get_wallet_transaction(&name, convert::rpc_id(id)))?;
            let verified = self.verify(s, id, &raw)?;
            let status = Status::read(
                &raw,
                &items.entries,
                &mut self.left.max_conflict_ids_per_sync,
            )?;
            round.insert(verified, raw, items, status)?;
        }
        round.check_blocks(w)?;
        self.check_missing(s, w, &round)?;
        Ok(round)
    }

    fn history(&mut self, round: &mut Round) -> Result<BTreeMap<Txid, History>, SyncError> {
        let name = self.name.clone();
        let since = self.call(|b| b.list_since_block(&name, None, 1, false, true))?;
        if convert::hash(since.last_block) != round.tip.1 || !since.removed.is_empty() {
            return Err(inconsistent());
        }
        let mut history = BTreeMap::<Txid, History>::new();
        for entry in since.transactions {
            history
                .entry(convert::id(entry.txid))
                .or_default()
                .entries
                .push(entry);
        }
        for out in self.call(|b| b.list_unspent(&name, 0, i32::MAX as u32))? {
            let id = convert::id(out.txid);
            if !round.unspent.insert(OutPoint::new(id, out.vout)) {
                return Err(inconsistent());
            }
            history.entry(id).or_default().outputs.push(out);
        }
        Ok(history)
    }

    fn verify(
        &mut self,
        s: &CoreSession,
        id: Txid,
        raw: &WalletTxRaw,
    ) -> Result<VerifiedTx, SyncError> {
        let bytes = &mut self.left.max_tx_bytes_per_sync;
        *bytes = bytes
            .checked_sub(raw.raw_tx.len())
            .ok_or(SyncError::SyncIncomplete)?;
        if convert::id(raw.txid) != id {
            return Err(inconsistent());
        }
        // A txid alone does not identify the witness.
        if let Some(hit) = s.raw_cache.get(&id).filter(|t| t.raw_bytes() == raw.raw_tx) {
            return Ok(hit.clone());
        }
        Ok(verify_raw_tx(&raw.raw_tx, Some(id))?)
    }
}

impl Round {
    fn new(chain: &ChainInfo) -> Self {
        Self {
            tip: (chain.blocks, convert::hash(chain.best_block_hash)),
            transactions: BTreeMap::new(),
            unspent: BTreeSet::new(),
        }
    }

    fn insert(
        &mut self,
        verified: VerifiedTx,
        raw: WalletTxRaw,
        items: History,
        status: Status,
    ) -> Result<(), SyncError> {
        let anchor = anchor_at(self.tip.0, &raw)?;
        if items.entries.iter().any(|e| {
            e.confirmations != raw.confirmations
                || e.block_height != raw.block_height
                || e.block_hash != raw.block_hash
        }) {
            return Err(inconsistent());
        }
        for out in items.outputs {
            check_output(&verified, &out, raw.confirmations)?;
        }
        self.transactions.insert(
            verified.txid(),
            Observed {
                verified,
                anchor,
                status,
            },
        );
        Ok(())
    }

    fn check_blocks(&self, w: &WalletState) -> Result<(), SyncError> {
        let mut hashes = BTreeMap::from([self.tip]);
        for (h, hash) in self.transactions.values().filter_map(|tx| tx.anchor) {
            if w.header_chain().hash_at(h).is_some_and(|old| old != hash)
                || hashes.insert(h, hash).is_some_and(|old| old != hash)
            {
                return Err(inconsistent());
            }
        }
        Ok(())
    }
}

fn check_output(tx: &VerifiedTx, coin: &CoreUtxo, confirmations: i64) -> Result<(), SyncError> {
    let output = tx
        .transaction()
        .output
        .get(coin.vout as usize)
        .ok_or_else(inconsistent)?;
    if u64::try_from(confirmations) != Ok(coin.confirmations)
        || coin.amount_sats != output.value.to_sat()
        || coin.script_pubkey != output.script_pubkey.as_bytes()
    {
        return Err(inconsistent());
    }
    Ok(())
}

fn anchor_at(height: u64, raw: &WalletTxRaw) -> Result<Option<Block>, SyncError> {
    match (raw.block_height, raw.block_hash, raw.confirmations) {
        (Some(h), Some(hash), n) if h <= height && n > 0 && n as u64 == height - h + 1 => {
            Ok(Some((h, convert::hash(hash))))
        }
        (None, None, n) if n <= 0 => Ok(None),
        _ => Err(inconsistent()),
    }
}
