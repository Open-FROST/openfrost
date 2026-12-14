//! These tests check BIP-113 Median-Time-Past on the headers after a non-genesis checkpoint.

#![forbid(unsafe_code)]

use bitcoin::block::{Header, Version};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, CompactTarget, TxMerkleNode};
use ofw_wallet::{Checkpoint, HeaderChain, WalletError, WalletNetwork, PRIOR_TIMES_LEN};

const REGTEST_BITS: u32 = 0x207f_ffff;
const CP_HEIGHT: u64 = 2_016;
const CP_TIME: u32 = 1_700_000_000;
const SPACING: u32 = 600;
const MTP_SPAN: usize = 11;

fn checkpoint(prior_times: [u32; PRIOR_TIMES_LEN]) -> Checkpoint {
    let hash = BlockHash::from_byte_array([0x11; 32]);
    let bits = CompactTarget::from_consensus(REGTEST_BITS);
    Checkpoint::new(
        WalletNetwork::Regtest,
        CP_HEIGHT,
        hash,
        bits,
        CP_TIME,
        prior_times,
    )
    .unwrap()
}

fn mine(prev: BlockHash, time: u32) -> (BlockHash, [u8; 80]) {
    let mut header = Header {
        version: Version::ONE,
        prev_blockhash: prev,
        merkle_root: TxMerkleNode::all_zeros(),
        time,
        bits: CompactTarget::from_consensus(REGTEST_BITS),
        nonce: 0,
    };
    while header.validate_pow(header.target()).is_err() {
        header.nonce += 1;
    }
    (header.block_hash(), serialize(&header).try_into().unwrap())
}

fn median_of_last_eleven(times: &[u32]) -> u32 {
    let mut last = times[times.len() - MTP_SPAN..].to_vec();
    last.sort_unstable();
    last[MTP_SPAN / 2]
}

/// Walks `cp + 1..=cp + 12`, so the window moves from prior times to stored headers only.
fn assert_mtp_enforced_after(prior_times: [u32; PRIOR_TIMES_LEN]) {
    let cp = checkpoint(prior_times);
    let mut chain = HeaderChain::new(cp);
    let mut times = prior_times.to_vec();
    times.push(CP_TIME);
    let mut prev = cp.hash();
    for height in CP_HEIGHT + 1..=CP_HEIGHT + 12 {
        let median = median_of_last_eleven(&times);
        for stale in [median - 1, median] {
            let (_, raw) = mine(prev, stale);
            let res = chain.apply_headers(height, &[raw]);
            assert_eq!(res, Err(WalletError::InvalidHeader), "height {height}");
        }
        let (hash, raw) = mine(prev, median + 1);
        chain.apply_headers(height, &[raw]).unwrap();
        times.push(median + 1);
        prev = hash;
    }
}

#[test]
fn headers_after_a_checkpoint_enforce_median_time_past() {
    assert_mtp_enforced_after(std::array::from_fn(|i| CP_TIME - SPACING * (10 - i as u32)));
}

#[test]
fn prior_times_later_than_the_checkpoint_set_the_median() {
    assert_mtp_enforced_after(std::array::from_fn(|i| CP_TIME + 7_000 - 100 * i as u32));
}

#[test]
fn the_checkpoint_returns_its_prior_times_and_genesis_has_none() {
    let prior = std::array::from_fn(|i| CP_TIME - i as u32);
    assert_eq!(checkpoint(prior).prior_times(), &prior);
    assert!(Checkpoint::genesis(WalletNetwork::Regtest)
        .prior_times()
        .is_empty());
}
