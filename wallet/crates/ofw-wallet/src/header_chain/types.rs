//! This module defines SPV checkpoints and reorg reports for [`crate::HeaderChain`].

use bitcoin::constants::genesis_block;
use bitcoin::{BlockHash, CompactTarget, Target};

use crate::header_chain::DIFFICULTY_INTERVAL;
use crate::{WalletError, WalletNetwork};

/// This defines a 2016-block-aligned SPV trust anchor (`height % 2016 == 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// This is the network that owns this checkpoint.
    pub network: WalletNetwork,
    /// This is the block height, which must be a multiple of 2,016.
    pub height: u64,
    /// This is the trusted block hash at `height`.
    pub hash: BlockHash,
    /// This is the compact difficulty target at `height`.
    pub bits: CompactTarget,
    /// This is the block timestamp in Unix seconds at `height`.
    pub time: u32,
}

impl Checkpoint {
    /// `new` validates alignment and target bounds before constructing a custom [`Checkpoint`].
    pub fn new(
        network: WalletNetwork,
        height: u64,
        hash: BlockHash,
        bits: CompactTarget,
        time: u32,
    ) -> Result<Self, WalletError> {
        if !height.is_multiple_of(DIFFICULTY_INTERVAL) {
            return Err(WalletError::InvalidCheckpoint);
        }
        decode_compact_target(network, bits).map_err(|_| WalletError::InvalidCheckpoint)?;
        Ok(Self {
            network,
            height,
            hash,
            bits,
            time,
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
