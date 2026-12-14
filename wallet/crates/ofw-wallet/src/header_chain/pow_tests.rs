//! Unit tests for difficulty retargets and Testnet4 BIP-94 timewarp rules.

use bitcoin::block::{Header, Version};
use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, CompactTarget, TxMerkleNode, Work};

use super::{expected_retarget_bits, verify_difficulty, HeaderEntry};
use crate::{WalletError, WalletNetwork};

fn make_entry(hash: BlockHash, bits: u32, time: u32) -> HeaderEntry {
    HeaderEntry {
        hash,
        bits: CompactTarget::from_consensus(bits),
        time,
        total_work: Work::from_be_bytes([0u8; 32]),
        raw: None,
    }
}

fn candidate_header(prev: BlockHash, bits: CompactTarget, time: u32) -> Header {
    Header {
        version: Version::ONE,
        prev_blockhash: prev,
        merkle_root: TxMerkleNode::all_zeros(),
        time,
        bits,
        nonce: 0,
    }
}

#[test]
fn signet_retarget_accepts_valid_and_refuses_tampered_bits() {
    let e0 = make_entry(BlockHash::all_zeros(), 503_543_726, 1_598_918_400);
    let p = make_entry(
        BlockHash::from_byte_array([0x42; 32]),
        503_543_726,
        1_599_332_177,
    );
    let lookup = |h: u64| match h {
        0 => Some(&e0),
        2015 => Some(&p),
        _ => None,
    };
    let ok_bits = CompactTarget::from_consensus(503_394_215);
    let bad_bits = CompactTarget::from_consensus(503_543_726);
    let good = candidate_header(p.hash, ok_bits, 1_599_332_844);
    let bad = candidate_header(p.hash, bad_bits, 1_599_332_844);
    assert_eq!(
        verify_difficulty(WalletNetwork::Signet, 2016, &good, &p, &lookup),
        Ok(())
    );
    assert_eq!(
        verify_difficulty(WalletNetwork::Signet, 2016, &bad, &p, &lookup),
        Err(WalletError::InvalidDifficultyTransition)
    );
}

#[test]
fn testnet4_bip94_retarget_enforces_timewarp_bound() {
    let e0 = make_entry(BlockHash::all_zeros(), 0x1d00_ffff, 1_714_777_860);
    let p = make_entry(
        BlockHash::from_byte_array([2; 32]),
        0x1d00_ffff,
        1_715_987_460,
    );
    let lookup = |h: u64| match h {
        0 => Some(&e0),
        2015 => Some(&p),
        _ => None,
    };
    let exp = expected_retarget_bits(WalletNetwork::Testnet4, e0.bits, e0.time, p.time);
    let too_old = candidate_header(p.hash, exp, p.time - 601);
    let ok_edge = candidate_header(p.hash, exp, p.time - 600);
    assert_eq!(
        verify_difficulty(WalletNetwork::Testnet4, 2016, &too_old, &p, &lookup),
        Err(WalletError::InvalidHeader)
    );
    assert_eq!(
        verify_difficulty(WalletNetwork::Testnet4, 2016, &ok_edge, &p, &lookup),
        Ok(())
    );
}

#[test]
fn testnet4_retargets_from_epoch_start_bits_and_testnet3_from_parent_bits() {
    const TWO_WEEKS: u32 = 1_209_600;
    let e0 = make_entry(BlockHash::all_zeros(), 0x1c3f_ffc0, 1_714_777_860);
    let p = make_entry(
        BlockHash::from_byte_array([2; 32]),
        0x1d00_ffff,
        1_714_777_860 + TWO_WEEKS,
    );
    let lookup = |h: u64| match h {
        2016 => Some(&e0),
        4031 => Some(&p),
        _ => None,
    };
    let cases = [
        (WalletNetwork::Testnet4, e0.bits, p.bits),
        (WalletNetwork::Testnet3, p.bits, e0.bits),
    ];
    for (net, kept, refused) in cases {
        let good = candidate_header(p.hash, kept, p.time + 600);
        let bad = candidate_header(p.hash, refused, p.time + 600);
        assert_eq!(verify_difficulty(net, 4032, &good, &p, &lookup), Ok(()));
        assert_eq!(
            verify_difficulty(net, 4032, &bad, &p, &lookup),
            Err(WalletError::InvalidDifficultyTransition)
        );
    }
}
