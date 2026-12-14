//! This module checks block header Proof of Work and consensus difficulty transitions.

use bitcoin::block::Header;
use bitcoin::consensus::deserialize;
use bitcoin::{BlockHash, CompactTarget, Target, Work};

use crate::header_chain::types::decode_compact_target;
use crate::header_chain::Checkpoint;
use crate::{WalletError, WalletNetwork};

/// Bitcoin difficulty retarget epoch length in blocks.
pub const DIFFICULTY_INTERVAL: u64 = 2_016;

/// BIP-113 Median-Time-Past window length in blocks.
const MTP_SPAN: u64 = 11;

/// Regtest fixed compact difficulty target, which every Regtest header and checkpoint carries.
pub(super) const REGTEST_BITS: u32 = 0x207f_ffff;

/// Testnet minimum-difficulty 20-minute block gap rule in seconds.
const TESTNET_MIN_DIFF_GAP_SECS: u32 = 1_200;

/// BIP-94 maximum backward timestamp step on a Testnet4 retarget boundary in seconds.
const BIP94_MAX_TIMEWARP_SECS: u32 = 600;

/// Maximum allowed block timestamp ahead of the caller's wall clock (2 hours).
const MAX_FUTURE_BLOCK_TIME_SECS: u64 = 2 * 60 * 60;

/// Validated block header metadata stored in [`crate::HeaderChain`].
#[derive(Clone, PartialEq, Eq)]
pub(super) struct HeaderEntry {
    pub(super) hash: BlockHash,
    pub(super) bits: CompactTarget,
    pub(super) time: u32,
    pub(super) total_work: Work,
    pub(super) raw: Option<[u8; 80]>,
}

/// `expected_retarget_bits` computes the consensus compact target for a 2016-block retarget.
///
/// Invalid or above-limit `base_bits` values are clamped to the network PoW limit before math
/// so callers never trigger a 256-bit multiplication overflow.
pub fn expected_retarget_bits(
    network: WalletNetwork,
    base_bits: CompactTarget,
    epoch_start_time: u32,
    prev_time: u32,
) -> CompactTarget {
    let params = network.to_bitcoin_network().params();
    let safe_base = match decode_compact_target(network, base_bits) {
        Ok(_) => base_bits,
        Err(_) => params.max_attainable_target.to_compact_lossy(),
    };
    let timespan = u64::from(prev_time.saturating_sub(epoch_start_time));
    CompactTarget::from_next_work_required(safe_base, timespan, params)
}

/// Validates one candidate 80-byte header at `height` using `lookup` for its ancestors.
pub(super) fn validate_next_header<'a, F>(
    checkpoint: &Checkpoint,
    height: u64,
    raw: &[u8; 80],
    now_unix: Option<u64>,
    lookup: F,
) -> Result<HeaderEntry, WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    let parent = lookup(height - 1).ok_or(WalletError::BrokenHeaderChain)?;
    let header: Header = deserialize(raw).map_err(|_| WalletError::InvalidHeader)?;
    if header.prev_blockhash != parent.hash {
        return Err(WalletError::BrokenHeaderChain);
    }
    check_future_time(header.time, now_unix)?;
    verify_median_time_past(checkpoint, height, header.time, &lookup)?;
    verify_difficulty(checkpoint.network(), height, &header, parent, &lookup)?;
    let target = verify_pow_target(checkpoint.network(), &header)?;
    Ok(HeaderEntry {
        hash: header.block_hash(),
        bits: header.bits,
        time: header.time,
        total_work: parent.total_work + target.to_work(),
        raw: Some(*raw),
    })
}

fn check_future_time(header_time: u32, now_unix: Option<u64>) -> Result<(), WalletError> {
    if let Some(now) = now_unix {
        if u64::from(header_time) > now.saturating_add(MAX_FUTURE_BLOCK_TIME_SECS) {
            return Err(WalletError::InvalidHeader);
        }
    }
    Ok(())
}

/// Enforces BIP-113 `header.time > median_time_past` over up to 11 ancestor headers.
///
/// Ancestors below a non-genesis checkpoint come from [`Checkpoint::prior_times`], so every
/// header after the checkpoint gets the full check.
fn verify_median_time_past<'a, F>(
    checkpoint: &Checkpoint,
    height: u64,
    header_time: u32,
    lookup: &F,
) -> Result<(), WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    let count = height.min(MTP_SPAN) as usize;
    let mut times = [0u32; MTP_SPAN as usize];
    for (idx, slot) in times.iter_mut().take(count).enumerate() {
        let h = height - 1 - (idx as u64);
        let time = lookup(h)
            .map(|e| e.time)
            .or_else(|| checkpoint.prior_time_at(h));
        *slot = time.ok_or(WalletError::BrokenHeaderChain)?;
    }
    times[..count].sort_unstable();
    if header_time <= times[count / 2] {
        return Err(WalletError::InvalidHeader);
    }
    Ok(())
}

/// Verifies `header.bits` under `SetCompact` bounds and Proof of Work.
fn verify_pow_target(network: WalletNetwork, header: &Header) -> Result<Target, WalletError> {
    let target = decode_compact_target(network, header.bits)?;
    header
        .validate_pow(target)
        .map_err(|_| WalletError::InvalidProofOfWork)?;
    Ok(target)
}

/// Enforces per-network difficulty continuity and 2016-block retarget rules.
fn verify_difficulty<'a, F>(
    network: WalletNetwork,
    height: u64,
    header: &Header,
    parent: &HeaderEntry,
    lookup: &F,
) -> Result<(), WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    match network {
        WalletNetwork::Regtest => {
            if header.bits != CompactTarget::from_consensus(REGTEST_BITS) {
                return Err(WalletError::InvalidDifficultyTransition);
            }
            Ok(())
        }
        WalletNetwork::Main | WalletNetwork::Signet => {
            verify_strict_retarget(network, height, header, parent, lookup)
        }
        WalletNetwork::Testnet3 | WalletNetwork::Testnet4 => {
            verify_testnet_difficulty(network, height, header, parent, lookup)
        }
    }
}

/// Enforces strict Mainnet and Signet difficulty continuity and 2016-block retargets.
fn verify_strict_retarget<'a, F>(
    network: WalletNetwork,
    height: u64,
    header: &Header,
    parent: &HeaderEntry,
    lookup: &F,
) -> Result<(), WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    if !height.is_multiple_of(DIFFICULTY_INTERVAL) {
        if header.bits != parent.bits {
            return Err(WalletError::InvalidDifficultyTransition);
        }
        return Ok(());
    }
    let epoch_start = lookup(height - DIFFICULTY_INTERVAL).ok_or(WalletError::BrokenHeaderChain)?;
    let expected = expected_retarget_bits(network, parent.bits, epoch_start.time, parent.time);
    if header.bits != expected {
        return Err(WalletError::InvalidDifficultyTransition);
    }
    Ok(())
}

/// Enforces Testnet3 and Testnet4 difficulty rules including the 20-minute exception.
fn verify_testnet_difficulty<'a, F>(
    network: WalletNetwork,
    height: u64,
    header: &Header,
    parent: &HeaderEntry,
    lookup: &F,
) -> Result<(), WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    if height.is_multiple_of(DIFFICULTY_INTERVAL) {
        return verify_testnet_retarget(network, height, header, parent, lookup);
    }
    let min_bits = network
        .to_bitcoin_network()
        .params()
        .max_attainable_target
        .to_compact_lossy();
    let expected = if header.time > parent.time.saturating_add(TESTNET_MIN_DIFF_GAP_SECS) {
        min_bits
    } else {
        last_non_min_bits(height - 1, min_bits, lookup)?
    };
    if header.bits != expected {
        return Err(WalletError::InvalidDifficultyTransition);
    }
    Ok(())
}

/// Checks Testnet3/Testnet4 2016-block retarget boundaries (BIP-94 uses epoch-start `bits`).
fn verify_testnet_retarget<'a, F>(
    network: WalletNetwork,
    height: u64,
    header: &Header,
    parent: &HeaderEntry,
    lookup: &F,
) -> Result<(), WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    if network == WalletNetwork::Testnet4
        && header.time < parent.time.saturating_sub(BIP94_MAX_TIMEWARP_SECS)
    {
        return Err(WalletError::InvalidHeader);
    }
    let epoch_start = lookup(height - DIFFICULTY_INTERVAL).ok_or(WalletError::BrokenHeaderChain)?;
    let base_bits = match network {
        WalletNetwork::Testnet4 => epoch_start.bits,
        _ => parent.bits,
    };
    let expected = expected_retarget_bits(network, base_bits, epoch_start.time, parent.time);
    if header.bits != expected {
        return Err(WalletError::InvalidDifficultyTransition);
    }
    Ok(())
}

/// Walks back inside the current epoch to find the last non-minimum-difficulty block's `bits`.
fn last_non_min_bits<'a, F>(
    mut h: u64,
    min_bits: CompactTarget,
    lookup: &F,
) -> Result<CompactTarget, WalletError>
where
    F: Fn(u64) -> Option<&'a HeaderEntry>,
{
    loop {
        let entry = lookup(h).ok_or(WalletError::BrokenHeaderChain)?;
        if h.is_multiple_of(DIFFICULTY_INTERVAL) || entry.bits != min_bits {
            return Ok(entry.bits);
        }
        h -= 1;
    }
}

#[cfg(test)]
#[path = "pow_tests.rs"]
mod tests;
