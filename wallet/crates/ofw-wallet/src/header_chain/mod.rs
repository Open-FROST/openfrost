//! This module verifies a Proof-of-Work block header chain anchored at a checkpoint.
//!
//! The chain checks parent links, Median-Time-Past, future timestamps, difficulty, Proof of Work,
//! and fork work. Wallet commits can compact the verified chain at a difficulty boundary.

mod pow;
mod types;

use std::collections::BTreeMap;
use std::fmt;

use bitcoin::consensus::serialize;
use bitcoin::constants::genesis_block;
use bitcoin::{BlockHash, Work};

use crate::WalletError;

pub use pow::{expected_retarget_bits, DIFFICULTY_INTERVAL};
use pow::{validate_next_header, HeaderEntry};
pub use types::{Checkpoint, ReorgInfo, PRIOR_TIMES_LEN};

/// This tracks a Proof-of-Work verified Bitcoin header chain anchored at one [`Checkpoint`].
#[derive(Clone, PartialEq, Eq)]
pub struct HeaderChain {
    checkpoint: Checkpoint,
    headers: BTreeMap<u64, HeaderEntry>,
    tip_height: u64,
}

impl fmt::Debug for HeaderChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeaderChain")
            .field("network", &self.checkpoint.network())
            .field("checkpoint_height", &self.checkpoint.height())
            .field("tip_height", &self.tip_height)
            .finish()
    }
}

impl HeaderChain {
    /// `new` creates a header chain anchored at `checkpoint`.
    ///
    /// [`Checkpoint`] constructors check alignment and target bounds, and [`Checkpoint::new`]
    /// requires ten prior timestamps. The caller vouches for the values of those timestamps, as
    /// for the hash, bits, and time of the checkpoint.
    pub fn new(checkpoint: Checkpoint) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert(
            checkpoint.height(),
            HeaderEntry {
                hash: checkpoint.hash(),
                bits: checkpoint.bits(),
                time: checkpoint.time(),
                total_work: Work::from_be_bytes([0u8; 32]),
                raw: genesis_raw_if_matching(checkpoint),
            },
        );
        Self {
            checkpoint,
            headers,
            tip_height: checkpoint.height(),
        }
    }

    /// `checkpoint` returns the immutable trust anchor of this chain.
    pub const fn checkpoint(&self) -> Checkpoint {
        self.checkpoint
    }

    /// `tip` returns `(height, hash)` of the active highest-work tip.
    pub fn tip(&self) -> (u64, BlockHash) {
        let entry = &self.headers[&self.tip_height];
        (self.tip_height, entry.hash)
    }

    /// `hash_at` returns the verified block hash at `height`, if present.
    pub fn hash_at(&self, height: u64) -> Option<BlockHash> {
        self.headers.get(&height).map(|entry| entry.hash)
    }

    /// `header_bytes_at` borrows the verified 80-byte header at `height`, if stored.
    pub fn header_bytes_at(&self, height: u64) -> Option<&[u8; 80]> {
        self.headers.get(&height).and_then(|e| e.raw.as_ref())
    }

    /// `apply_headers` atomically validates and commits contiguous 80-byte headers starting at
    /// `start_height`.
    ///
    /// A batch that replaces stored headers commits only when its tip has strictly more
    /// cumulative work than the active tip, and then returns the [`ReorgInfo`].
    pub fn apply_headers(
        &mut self,
        start_height: u64,
        raw_headers: &[[u8; 80]],
    ) -> Result<Option<ReorgInfo>, WalletError> {
        self.apply_headers_at_time(start_height, raw_headers, None)
    }

    /// `apply_headers_at_time` validates contiguous headers with an optional wall-clock timestamp
    /// enforcing Bitcoin's 2-hour future block time limit.
    pub fn apply_headers_at_time(
        &mut self,
        start_height: u64,
        raw_headers: &[[u8; 80]],
        now_unix: Option<u64>,
    ) -> Result<Option<ReorgInfo>, WalletError> {
        if raw_headers.is_empty() {
            return Ok(None);
        }
        if start_height <= self.checkpoint.height() {
            return Err(WalletError::ReorgBelowCheckpoint);
        }
        if start_height > self.tip_height.saturating_add(1) {
            return Err(WalletError::BrokenHeaderChain);
        }
        let staged = self.stage_batch(start_height, raw_headers, now_unix)?;
        self.commit_staged(start_height, staged)
    }

    /// Validates every header in `raw_headers` into a temporary map without mutating `self`.
    fn stage_batch(
        &self,
        start_height: u64,
        raw_headers: &[[u8; 80]],
        now_unix: Option<u64>,
    ) -> Result<BTreeMap<u64, HeaderEntry>, WalletError> {
        let mut staged = BTreeMap::<u64, HeaderEntry>::new();
        for (offset, raw) in raw_headers.iter().enumerate() {
            let height = start_height
                .checked_add(offset as u64)
                .ok_or(WalletError::BrokenHeaderChain)?;
            let entry = validate_next_header(&self.checkpoint, height, raw, now_unix, |h| {
                staged
                    .get(&h)
                    .or_else(|| (h < start_height).then(|| self.headers.get(&h)).flatten())
            })?;
            staged.insert(height, entry);
        }
        Ok(staged)
    }

    /// Commits a validated batch, enforcing strictly greater cumulative work on forks.
    fn commit_staged(
        &mut self,
        start_height: u64,
        staged: BTreeMap<u64, HeaderEntry>,
    ) -> Result<Option<ReorgInfo>, WalletError> {
        let new_tip_height = start_height + (staged.len() as u64 - 1);
        let Some(div_height) = self.first_divergence(&staged) else {
            self.headers.extend(staged);
            self.tip_height = self.tip_height.max(new_tip_height);
            return Ok(None);
        };
        let old_tip_entry = &self.headers[&self.tip_height];
        let new_tip_entry = &staged[&new_tip_height];
        if new_tip_entry.total_work <= old_tip_entry.total_work {
            return Err(WalletError::InsufficientChainWork);
        }
        let info = ReorgInfo {
            common_height: div_height - 1,
            old_tip: old_tip_entry.hash,
            new_tip: new_tip_entry.hash,
        };
        self.headers.split_off(&div_height);
        self.headers.extend(staged);
        self.tip_height = new_tip_height;
        Ok(Some(info))
    }

    fn first_divergence(&self, staged: &BTreeMap<u64, HeaderEntry>) -> Option<u64> {
        staged.iter().find_map(|(&h, entry)| {
            self.headers
                .get(&h)
                .filter(|old| old.hash != entry.hash)
                .map(|_| h)
        })
    }
}

/// Returns the 80-byte genesis header when `checkpoint` matches the network's genesis block.
fn genesis_raw_if_matching(checkpoint: Checkpoint) -> Option<[u8; 80]> {
    if checkpoint.height() != 0 {
        return None;
    }
    let genesis = genesis_block(checkpoint.network().to_bitcoin_network()).header;
    (genesis.block_hash() == checkpoint.hash())
        .then(|| serialize(&genesis).try_into().ok())
        .flatten()
}

impl HeaderChain {
    /// Both chains must count work from the same checkpoint, even after compaction.
    pub(crate) fn fork_from(&self, active: &Self) -> Result<Option<u64>, WalletError> {
        if self.checkpoint != active.checkpoint {
            return Err(WalletError::InvalidCheckpoint);
        }
        if self.hash_at(active.tip_height) == Some(active.tip().1) {
            return Ok(None);
        }
        if self.headers[&self.tip_height].total_work
            <= active.headers[&active.tip_height].total_work
        {
            return Err(WalletError::InsufficientChainWork);
        }
        let fork = active
            .first_divergence(&self.headers)
            .ok_or(WalletError::BrokenHeaderChain)?;
        Ok(Some(fork - 1))
    }

    /// Forgets the headers above `height`. The checkpoint always stays.
    pub(crate) fn truncate(&mut self, height: u64) {
        let height = height.max(self.checkpoint.height());
        if height < self.tip_height {
            self.headers.split_off(&(height + 1));
            self.tip_height = height;
        }
    }

    /// Drops full difficulty periods only after the wallet has checked the complete history.
    /// The checkpoint ends at `floor` or later. A `floor` off a difficulty boundary or above the
    /// tip gives [`WalletError::InvalidCheckpoint`].
    pub(crate) fn compact(&mut self, max_reorg_depth: u64, floor: u64) -> Result<(), WalletError> {
        if !floor.is_multiple_of(DIFFICULTY_INTERVAL) || floor > self.tip_height {
            return Err(WalletError::InvalidCheckpoint);
        }
        let retain = max_reorg_depth.max(DIFFICULTY_INTERVAL);
        let periods = self.tip_height.saturating_sub(retain) / DIFFICULTY_INTERVAL;
        let height = floor.max(periods * DIFFICULTY_INTERVAL);
        if height <= self.checkpoint.height() {
            return Ok(());
        }
        let first = height - PRIOR_TIMES_LEN as u64;
        let block = &self.headers[&height];
        self.checkpoint = Checkpoint::new(
            self.checkpoint.network(),
            height,
            block.hash,
            block.bits,
            block.time,
            std::array::from_fn(|i| self.headers[&(first + i as u64)].time),
        )?;
        let base = block.total_work;
        self.headers = self.headers.split_off(&height);
        for (&h, entry) in &mut self.headers {
            entry.total_work = entry.total_work - base;
            if h == height {
                entry.raw = None;
            }
        }
        Ok(())
    }
}
