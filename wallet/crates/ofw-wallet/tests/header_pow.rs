#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::block::{Header, Version as BlockVersion};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, CompactTarget, TxMerkleNode};
use ofw_wallet::{
    expected_retarget_bits, Checkpoint, HeaderChain, WalletError, WalletNetwork, PRIOR_TIMES_LEN,
};

fn mine_regtest_header(
    prev: BlockHash,
    merkle: TxMerkleNode,
    time: u32,
    nonce_seed: u32,
) -> (Header, [u8; 80]) {
    let mut header = Header {
        version: BlockVersion::ONE,
        prev_blockhash: prev,
        merkle_root: merkle,
        time,
        bits: CompactTarget::from_consensus(0x207f_ffff),
        nonce: nonce_seed,
    };
    let target = header.target();
    while header.validate_pow(target).is_err() {
        header.nonce = header.nonce.wrapping_add(1);
    }
    (header, serialize(&header).try_into().unwrap())
}

fn mainnet_blocks_1_and_2(genesis: Checkpoint) -> (Header, [u8; 80], Header, [u8; 80]) {
    let b1 = Header {
        version: BlockVersion::ONE,
        prev_blockhash: genesis.hash(),
        merkle_root: TxMerkleNode::from_str(
            "0e3e2357e806b6cdb1f70b54c3a3a17b6714ee1f0e68bebb44a74b1efd512098",
        )
        .unwrap(),
        time: 1_231_469_665,
        bits: CompactTarget::from_consensus(0x1d00_ffff),
        nonce: 2_573_394_689,
    };
    let b2 = Header {
        version: BlockVersion::ONE,
        prev_blockhash: b1.block_hash(),
        merkle_root: TxMerkleNode::from_str(
            "9b0fc92260312ce44e74ef369f5c66bbb85848f2eddd5a7a1cde251e54ccfdd5",
        )
        .unwrap(),
        time: 1_231_469_744,
        bits: CompactTarget::from_consensus(0x1d00_ffff),
        nonce: 1_639_830_024,
    };
    (
        b1,
        serialize(&b1).try_into().unwrap(),
        b2,
        serialize(&b2).try_into().unwrap(),
    )
}

#[test]
fn mainnet_real_headers_verify_and_reject_low_diff() {
    let genesis = Checkpoint::genesis(WalletNetwork::Main);
    let mut chain = HeaderChain::new(genesis);
    let (b1, h1, b2, h2) = mainnet_blocks_1_and_2(genesis);
    assert_eq!(
        b1.block_hash().to_string(),
        "00000000839a8e6886ab5951d76f411475428afc90947ee320161bbf18eb6048"
    );
    let (_, fake_low) =
        mine_regtest_header(genesis.hash(), TxMerkleNode::all_zeros(), 1_231_469_665, 0);
    assert_eq!(
        chain.apply_headers(1, &[fake_low]),
        Err(WalletError::InvalidDifficultyTransition)
    );
    assert_eq!(chain.apply_headers(1, &[h1, h2]).unwrap(), None);
    assert_eq!(chain.tip(), (2, b2.block_hash()));
}

#[test]
fn mainnet_chain_rejects_bad_pow_and_broken_prev() {
    let genesis = Checkpoint::genesis(WalletNetwork::Main);
    let mut chain = HeaderChain::new(genesis);
    let (_, h1, b2, h2) = mainnet_blocks_1_and_2(genesis);
    chain.apply_headers(1, &[h1, h2]).unwrap();
    let bad_pow = Header {
        prev_blockhash: b2.block_hash(),
        nonce: 0,
        time: b2.time + 10,
        ..b2
    };
    assert_eq!(
        chain.apply_headers(3, &[serialize(&bad_pow).try_into().unwrap()]),
        Err(WalletError::InvalidProofOfWork)
    );
    let bad_prev = Header {
        prev_blockhash: genesis.hash(),
        time: b2.time + 10,
        ..b2
    };
    assert_eq!(
        chain.apply_headers(3, &[serialize(&bad_prev).try_into().unwrap()]),
        Err(WalletError::BrokenHeaderChain)
    );
    assert_eq!(chain.tip(), (2, b2.block_hash()));
}

#[test]
fn signet_retarget_vectors_match_consensus() {
    let up = expected_retarget_bits(
        WalletNetwork::Signet,
        CompactTarget::from_consensus(503_543_726),
        1_598_918_400,
        1_599_332_177,
    );
    let down = expected_retarget_bits(
        WalletNetwork::Signet,
        CompactTarget::from_consensus(503_394_215),
        1_599_332_844,
        1_600_591_200,
    );
    assert_eq!(up, CompactTarget::from_consensus(503_394_215));
    assert_eq!(down, CompactTarget::from_consensus(503_397_348));
}

#[test]
fn regtest_reorg_requires_strictly_greater_work() {
    let gen = Checkpoint::genesis(WalletNetwork::Regtest);
    let mut chain = HeaderChain::new(gen);
    let z = TxMerkleNode::all_zeros();
    let (b1, r1) = mine_regtest_header(gen.hash(), z, gen.time() + 600, 1);
    let (b2, r2) = mine_regtest_header(b1.block_hash(), z, gen.time() + 1200, 2);
    chain.apply_headers(1, &[r1, r2]).unwrap();
    let (f2, rf2) = mine_regtest_header(b1.block_hash(), z, gen.time() + 1300, 99);
    assert_eq!(
        chain.apply_headers(2, &[rf2]),
        Err(WalletError::InsufficientChainWork)
    );
    let (f3, rf3) = mine_regtest_header(f2.block_hash(), z, gen.time() + 1900, 100);
    let reorg = chain.apply_headers(2, &[rf2, rf3]).unwrap().unwrap();
    assert_eq!(
        (reorg.common_height, reorg.old_tip, reorg.new_tip),
        (1, b2.block_hash(), f3.block_hash())
    );
}

#[test]
fn custom_checkpoint_guards_alignment_and_reorg_below_checkpoint() {
    let gen = Checkpoint::genesis(WalletNetwork::Regtest);
    let (_, rf) = mine_regtest_header(gen.hash(), TxMerkleNode::all_zeros(), gen.time() + 600, 1);
    let custom = |height| {
        let prior = [gen.time(); PRIOR_TIMES_LEN];
        Checkpoint::new(
            WalletNetwork::Regtest,
            height,
            gen.hash(),
            gen.bits(),
            gen.time(),
            prior,
        )
    };
    assert_eq!(custom(100), Err(WalletError::InvalidCheckpoint));
    assert_eq!(custom(0), Err(WalletError::InvalidCheckpoint));
    let prior = [gen.time(); PRIOR_TIMES_LEN];
    let mainnet_bits = CompactTarget::from_consensus(0x1d00_ffff);
    let net = WalletNetwork::Regtest;
    let odd_bits = Checkpoint::new(net, 2016, gen.hash(), mainnet_bits, gen.time(), prior);
    assert_eq!(odd_bits, Err(WalletError::InvalidCheckpoint));
    let cp = custom(2016).unwrap();
    assert_eq!(cp.prior_times(), &[gen.time(); PRIOR_TIMES_LEN]);
    assert!(gen.prior_times().is_empty());
    let mut cp_chain = HeaderChain::new(cp);
    assert_eq!(
        cp_chain.apply_headers(2016, &[rf]),
        Err(WalletError::ReorgBelowCheckpoint)
    );
}
