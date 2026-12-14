#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::absolute::LockTime;
use bitcoin::bip32::Xpub;
use bitcoin::block::{Header, Version as BlockVersion};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::transaction::Version as TxVersion;
use bitcoin::{
    Amount, BlockHash, CompactTarget, OutPoint, ScriptBuf, Sequence, Transaction, TxIn,
    TxMerkleNode, TxOut, Txid, Witness,
};
use ofw_wallet::{
    expected_retarget_bits, verify_raw_tx, Checkpoint, HeaderChain, WalletDescriptor, WalletError,
    WalletNetwork,
};

const REGTEST_BITS: u32 = 0x207f_ffff;
const MAIN_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

fn mine_header(prev: BlockHash, merkle: TxMerkleNode, time: u32, bits: u32) -> (Header, [u8; 80]) {
    let mut header = Header {
        version: BlockVersion::ONE,
        prev_blockhash: prev,
        merkle_root: merkle,
        time,
        bits: CompactTarget::from_consensus(bits),
        nonce: 0,
    };
    let target = header.target();
    while header.validate_pow(target).is_err() {
        header.nonce = header.nonce.wrapping_add(1);
    }
    let raw: [u8; 80] = serialize(&header).try_into().unwrap();
    (header, raw)
}

fn make_coinbase(script_sig: Vec<u8>) -> Transaction {
    Transaction {
        version: TxVersion::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::null(),
            script_sig: ScriptBuf::from_bytes(script_sig),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        }],
        output: vec![TxOut {
            value: Amount::from_sat(50_000),
            script_pubkey: ScriptBuf::from_bytes(vec![0x6a, 0x04, 1, 2, 3, 4]),
        }],
    }
}

fn append_regtest_blocks(
    chain: &mut HeaderChain,
    mut prev: BlockHash,
    start_height: u64,
    start_time: u32,
    count: u32,
) -> BlockHash {
    for i in 0..count {
        let t = start_time + i * 600;
        let (h, raw) = mine_header(prev, TxMerkleNode::all_zeros(), t, REGTEST_BITS);
        chain
            .apply_headers(start_height + u64::from(i), &[raw])
            .unwrap();
        prev = h.block_hash();
    }
    prev
}

fn raw_header_with_bits(prev: BlockHash, time: u32, bits: u32) -> [u8; 80] {
    let hdr = Header {
        version: BlockVersion::ONE,
        prev_blockhash: prev,
        merkle_root: TxMerkleNode::all_zeros(),
        time,
        bits: CompactTarget::from_consensus(bits),
        nonce: 0,
    };
    serialize(&hdr).try_into().unwrap()
}

#[test]
fn set_compact_refuses_overflow_negative_and_clamps_retarget() {
    let bad_bits = [
        0x0000_0000,
        0x0100_0001,
        0x0280_0100,
        0x0380_0000,
        0x2101_0000,
        0x2200_0100,
        0x2300_0001,
        0x3d00_ffff,
    ];
    for raw in bad_bits {
        let bits = CompactTarget::from_consensus(raw);
        let res = Checkpoint::new(WalletNetwork::Main, 2016, BlockHash::all_zeros(), bits, 1);
        assert_eq!(res, Err(WalletError::InvalidCheckpoint));
        assert_ne!(
            expected_retarget_bits(WalletNetwork::Main, bits, 0, 10_000_000).to_consensus(),
            0
        );
    }
    let signet = expected_retarget_bits(
        WalletNetwork::Signet,
        CompactTarget::from_consensus(0x207f_ffff),
        0,
        10_000_000,
    );
    assert_eq!(signet.to_consensus(), 0x1e03_77ae);
}

#[test]
fn header_chain_refuses_overflow_and_negative_bits_in_headers() {
    let cp = Checkpoint::genesis(WalletNetwork::Main);
    let mut chain = HeaderChain::new(cp).unwrap();
    for raw_bits in [0x2300_0001, 0x3d00_ffff, 0x0280_0100] {
        let raw = raw_header_with_bits(cp.hash, cp.time + 600, raw_bits);
        assert!(chain.apply_headers(1, &[raw]).is_err());
    }
}

#[test]
fn header_chain_enforces_bip113_mtp_on_genesis_chain() {
    let cp = Checkpoint::genesis(WalletNetwork::Regtest);
    let mut chain = HeaderChain::new(cp).unwrap();
    let (_, bad_first) = mine_header(cp.hash, TxMerkleNode::all_zeros(), cp.time, REGTEST_BITS);
    assert_eq!(
        chain.apply_headers(1, &[bad_first]),
        Err(WalletError::InvalidHeader)
    );
    let tip = append_regtest_blocks(&mut chain, cp.hash, 1, cp.time + 600, 11);
    let mtp = cp.time + 6 * 600;
    let (_, bad_12) = mine_header(tip, TxMerkleNode::all_zeros(), mtp, REGTEST_BITS);
    assert_eq!(
        chain.apply_headers(12, &[bad_12]),
        Err(WalletError::InvalidHeader)
    );
    let (_, ok_12) = mine_header(tip, TxMerkleNode::all_zeros(), mtp + 1, REGTEST_BITS);
    chain.apply_headers(12, &[ok_12]).unwrap();
}

#[test]
fn header_chain_enforces_mtp_after_eleven_non_genesis_headers() {
    let cp_time = 1_700_000_000u32;
    let cp = Checkpoint::new(
        WalletNetwork::Regtest,
        2016,
        BlockHash::from_byte_array([0x11; 32]),
        CompactTarget::from_consensus(REGTEST_BITS),
        cp_time,
    )
    .unwrap();
    let mut chain = HeaderChain::new(cp).unwrap();
    let (h1, r1) = mine_header(
        cp.hash,
        TxMerkleNode::all_zeros(),
        cp_time - 10,
        REGTEST_BITS,
    );
    chain.apply_headers(2017, &[r1]).unwrap();
    let tip = append_regtest_blocks(&mut chain, h1.block_hash(), 2018, cp_time + 1200, 10);
    let mtp = cp_time + 6 * 600;
    let (_, bad) = mine_header(tip, TxMerkleNode::all_zeros(), mtp, REGTEST_BITS);
    assert_eq!(
        chain.apply_headers(2028, &[bad]),
        Err(WalletError::InvalidHeader)
    );
    let (_, ok) = mine_header(tip, TxMerkleNode::all_zeros(), mtp + 1, REGTEST_BITS);
    chain.apply_headers(2028, &[ok]).unwrap();
}

#[test]
fn verify_raw_tx_refuses_null_non_coinbase_input() {
    let in_a = TxIn {
        previous_output: OutPoint::new(Txid::from_byte_array([5; 32]), 0),
        script_sig: ScriptBuf::new(),
        sequence: Sequence::MAX,
        witness: Witness::new(),
    };
    let in_null = TxIn {
        previous_output: OutPoint::null(),
        ..in_a.clone()
    };
    let out = TxOut {
        value: Amount::from_sat(10_000),
        script_pubkey: ScriptBuf::from_bytes(vec![0x6a, 0x04, 1, 2, 3, 4]),
    };
    let tx_null = Transaction {
        version: TxVersion::TWO,
        lock_time: LockTime::ZERO,
        input: vec![in_a, in_null],
        output: vec![out],
    };
    assert_eq!(
        verify_raw_tx(&serialize(&tx_null), None),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn verify_raw_tx_enforces_coinbase_scriptsig_bounds() {
    let short = verify_raw_tx(&serialize(&make_coinbase(vec![1])), None);
    let long = verify_raw_tx(&serialize(&make_coinbase(vec![1; 101])), None);
    assert_eq!(short, Err(WalletError::InvalidTransaction));
    assert_eq!(long, Err(WalletError::InvalidTransaction));
    assert!(verify_raw_tx(&serialize(&make_coinbase(vec![1, 2])), None).is_ok());
    assert!(verify_raw_tx(&serialize(&make_coinbase(vec![1; 100])), None).is_ok());
}

#[test]
fn descriptor_parse_refuses_xpub_depth_overflow() {
    let mut xpub = Xpub::from_str(MAIN_XPUB).unwrap();
    xpub.depth = 255;
    assert_eq!(
        WalletDescriptor::parse(&format!("tr({xpub}/*)"), WalletNetwork::Main),
        Err(WalletError::InvalidDescriptor)
    );
    xpub.depth = 254;
    assert_eq!(
        WalletDescriptor::parse(&format!("tr({xpub}/<0;1>/*)"), WalletNetwork::Main),
        Err(WalletError::InvalidDescriptor)
    );
    assert!(WalletDescriptor::parse(&format!("tr({xpub}/*)"), WalletNetwork::Main).is_ok());
}
