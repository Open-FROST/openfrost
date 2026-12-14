//! This module defines SPV checkpoints and reorg reports for [`crate::HeaderChain`].

use bitcoin::constants::genesis_block;
use bitcoin::{BlockHash, CompactTarget, Target};

use crate::header_chain::pow::REGTEST_BITS;
use crate::header_chain::DIFFICULTY_INTERVAL;
use crate::{WalletError, WalletNetwork};

/// Number of block timestamps before a checkpoint that BIP-113 Median-Time-Past needs.
pub const PRIOR_TIMES_LEN: usize = 10;

/// This defines a 2016-block-aligned SPV trust anchor (`height % 2016 == 0`).
///
/// A checkpoint after genesis also carries the timestamps of the ten blocks before it, so
/// [`crate::HeaderChain`] checks Median-Time-Past from the first header after the checkpoint.
/// Only [`Checkpoint::genesis`] builds a checkpoint without prior timestamps, because no block
/// precedes the genesis block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    network: WalletNetwork,
    height: u64,
    hash: BlockHash,
    bits: CompactTarget,
    time: u32,
    prior_times: [u32; PRIOR_TIMES_LEN],
}

impl Checkpoint {
    /// `new` validates a checkpoint after genesis at a 2016-aligned `height`.
    ///
    /// `prior_times` holds the timestamps of the blocks at `height - 10..height`, oldest first.
    /// The caller trusts them as it trusts `hash`, `bits`, and `time`.
    ///
    /// # Errors
    ///
    /// A height of zero, a height that isn't 2016-aligned, or `bits` outside the network's
    /// `SetCompact` and PoW limits return [`WalletError::InvalidCheckpoint`]. On Regtest, `bits`
    /// other than `0x207fffff` also return this error, because every Regtest header carries those
    /// bits. Use [`Checkpoint::genesis`] for height zero.
    pub fn new(
        network: WalletNetwork,
        height: u64,
        hash: BlockHash,
        bits: CompactTarget,
        time: u32,
        prior_times: [u32; PRIOR_TIMES_LEN],
    ) -> Result<Self, WalletError> {
        if height == 0 || !height.is_multiple_of(DIFFICULTY_INTERVAL) {
            return Err(WalletError::InvalidCheckpoint);
        }
        decode_compact_target(network, bits).map_err(|_| WalletError::InvalidCheckpoint)?;
        let regtest_bits = CompactTarget::from_consensus(REGTEST_BITS);
        if network == WalletNetwork::Regtest && bits != regtest_bits {
            return Err(WalletError::InvalidCheckpoint);
        }
        Ok(Self {
            network,
            height,
            hash,
            bits,
            time,
            prior_times,
        })
    }

    /// `genesis` returns the consensus genesis checkpoint for `network`.
    pub fn genesis(network: WalletNetwork) -> Self {
        let header = genesis_block(network.to_bitcoin_network()).header;
        Self {
            network,
            height: 0,
            hash: header.block_hash(),
            bits: header.bits,
            time: header.time,
            prior_times: [0; PRIOR_TIMES_LEN],
        }
    }

    /// `default_for_birthday` returns the consensus genesis checkpoint for `network`.
    ///
    /// No hardcoded post-genesis block hashes are bundled. Callers that verify headers from a
    /// recent birthday should pass a trusted 2016-aligned checkpoint, so the chain doesn't hold
    /// every header since genesis.
    pub fn default_for_birthday(network: WalletNetwork, _birthday_height: u64) -> Self {
        Self::genesis(network)
    }

    /// `network` returns the network that owns this checkpoint.
    pub const fn network(&self) -> WalletNetwork {
        self.network
    }

    /// `height` returns the block height, a multiple of 2,016.
    pub const fn height(&self) -> u64 {
        self.height
    }

    /// `hash` returns the trusted block hash at `height`.
    pub const fn hash(&self) -> BlockHash {
        self.hash
    }

    /// `bits` returns the compact difficulty target at `height`.
    pub const fn bits(&self) -> CompactTarget {
        self.bits
    }

    /// `time` returns the block timestamp in Unix seconds at `height`.
    pub const fn time(&self) -> u32 {
        self.time
    }

    /// `prior_times` returns the timestamps of the ten blocks before `height`, oldest first.
    ///
    /// The genesis checkpoint returns an empty slice.
    pub fn prior_times(&self) -> &[u32] {
        if self.height == 0 {
            return &[];
        }
        &self.prior_times
    }

    /// Returns the timestamp of the block at `height` among the ten before this checkpoint.
    pub(super) fn prior_time_at(&self, height: u64) -> Option<u32> {
        let first = self.height.checked_sub(PRIOR_TIMES_LEN as u64)?;
        let idx = height.checked_sub(first)?;
        self.prior_times().get(usize::try_from(idx).ok()?).copied()
    }
}

/// Decodes `bits` under Bitcoin Core `SetCompact` rules and checks `network` PoW limits.
pub(super) fn decode_compact_target(
    network: WalletNetwork,
    bits: CompactTarget,
) -> Result<Target, WalletError> {
    let raw = bits.to_consensus();
    let size = raw >> 24;
    let word = raw & 0x007f_ffff;
    let mant = if size <= 3 {
        word >> (8 * (3 - size))
    } else {
        word
    };
    let negative = (raw & 0x0080_0000) != 0;
    let overflow = size > 34 || (word > 0xff && size > 33) || (word > 0xffff && size > 32);
    if mant == 0 || negative || overflow {
        return Err(WalletError::InvalidProofOfWork);
    }
    let target = Target::from_compact(bits);
    let max_target = network.to_bitcoin_network().params().max_attainable_target;
    if target == Target::ZERO || target > max_target {
        return Err(WalletError::InvalidProofOfWork);
    }
    Ok(target)
}

/// This describes a chain reorganization committed by [`crate::HeaderChain::apply_headers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReorgInfo {
    /// This is the highest shared ancestor height kept by both chains.
    pub common_height: u64,
    /// This is the superseded tip block hash.
    pub old_tip: BlockHash,
    /// This is the new highest-work tip block hash.
    pub new_tip: BlockHash,
}
