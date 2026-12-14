#![forbid(unsafe_code)]

use std::str::FromStr;

use bitcoin::absolute::LockTime;
use bitcoin::block::{Header, Version as BlockVersion};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::transaction::Version;
use bitcoin::{
    Amount, BlockHash, CompactTarget, OutPoint, ScriptBuf, Sequence, Transaction, TxIn,
    TxMerkleNode, TxOut, Txid, Witness,
};
use ofw_wallet::{
    bitcoin_block_hash_to_core, bitcoin_txid_to_core, bitcoin_txid_to_electrum,
    core_block_hash_to_bitcoin, core_txid_to_bitcoin, electrum_txid_to_bitcoin, verify_raw_tx,
    Checkpoint, HeaderChain, WalletError, WalletNetwork, MAX_MONEY, MAX_RAW_TX_BYTES,
};

fn build_tx(script_len: usize, witness: Witness, out_sats: u64) -> Transaction {
    let mut script_bytes = vec![0x6a, (script_len - 2) as u8];
    script_bytes.resize(script_len, 0xab);
    Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::new(Txid::from_byte_array([0x11; 32]), 0),
            script_sig: ScriptBuf::new(),
            sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
            witness,
        }],
        output: vec![TxOut {
            value: Amount::from_sat(out_sats),
            script_pubkey: ScriptBuf::from_bytes(script_bytes),
        }],
    }
}

#[test]
fn verify_raw_tx_blocks_cve_2017_12842_legacy_and_witness_padded_64_byte_base() {
    let legacy_64 = build_tx(4, Witness::new(), 50_000);
    let legacy_raw = serialize(&legacy_64);
    assert_eq!((legacy_64.base_size(), legacy_raw.len()), (64, 64));
    assert_eq!(
        verify_raw_tx(&legacy_raw, None),
        Err(WalletError::Forbidden64ByteTx)
    );
    let mut padded = Witness::new();
    padded.push([0x55u8; 64]);
    let segwit_64 = build_tx(4, padded, 50_000);
    let segwit_raw = serialize(&segwit_64);
    assert!(segwit_64.base_size() == 64 && segwit_raw.len() > 64);
    assert_eq!(
        verify_raw_tx(&segwit_raw, None),
        Err(WalletError::Forbidden64ByteTx)
    );
}

#[test]
fn verify_raw_tx_checks_txid_wtxid_and_trailing_bytes() {
    let mut witness = Witness::new();
    witness.push([0x77u8; 64]);
    let tx = build_tx(5, witness, 100_000);
    let raw = serialize(&tx);
    let txid = tx.compute_txid();
    let wtxid = Txid::from_byte_array(tx.compute_wtxid().to_byte_array());
    assert_ne!(txid, wtxid);
    let verified = verify_raw_tx(&raw, Some(txid)).unwrap();
    assert_eq!(
        (verified.txid(), verified.raw_bytes()),
        (txid, raw.as_slice())
    );
    assert!(!verified.is_coinbase() && verified.vsize() > 0 && verified.weight_wu() > 0);
    assert_eq!(
        verify_raw_tx(&raw, Some(wtxid)),
        Err(WalletError::TxidMismatch)
    );
    let mut trailing = raw;
    trailing.push(0x00);
    assert_eq!(
        verify_raw_tx(&trailing, None),
        Err(WalletError::InvalidTransaction)
    );
    assert_eq!(
        verify_raw_tx(&[], None),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn verify_raw_tx_refuses_duplicate_inputs_and_max_money_overflow() {
    let tx = build_tx(5, Witness::new(), 100_000);
    let mut dup_in = tx.clone();
    dup_in.input.push(dup_in.input[0].clone());
    assert_eq!(
        verify_raw_tx(&serialize(&dup_in), None),
        Err(WalletError::InvalidTransaction)
    );
    let mut over_max = build_tx(5, Witness::new(), MAX_MONEY);
    over_max.output.push(TxOut {
        value: Amount::from_sat(1),
        script_pubkey: ScriptBuf::new(),
    });
    assert_eq!(
        verify_raw_tx(&serialize(&over_max), None),
        Err(WalletError::AmountOutOfRange)
    );
}

#[test]
fn hash_wire_conversions_preserve_exact_rpc_hex_order() {
    let txid =
        Txid::from_str("4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b").unwrap();
    let (core_txid, elec_txid) = (bitcoin_txid_to_core(txid), bitcoin_txid_to_electrum(txid));
    assert_eq!(
        (core_txid.to_hex(), elec_txid.to_hex()),
        (txid.to_string(), txid.to_string())
    );
    assert_eq!(
        (
            core_txid_to_bitcoin(core_txid),
            electrum_txid_to_bitcoin(elec_txid)
        ),
        (txid, txid)
    );
    let bh =
        BlockHash::from_str("000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f")
            .unwrap();
    let core_bh = bitcoin_block_hash_to_core(bh);
    assert_eq!(
        (core_bh.to_hex(), core_block_hash_to_bitcoin(core_bh)),
        (bh.to_string(), bh)
    );
}

#[test]
fn verify_raw_tx_refuses_block_weight_and_base_size_overflow() {
    let mut big_script = vec![0x6a, 0x4e, 0x40, 0x42, 0x0f, 0x00];
    big_script.resize(1_000_006, 0xaa);
    let mut tx = build_tx(5, Witness::new(), 1_000);
    tx.output[0].script_pubkey = ScriptBuf::from_bytes(big_script);
    let raw = serialize(&tx);
    assert!(raw.len() <= MAX_RAW_TX_BYTES && tx.base_size() > 1_000_000);
    assert_eq!(
        verify_raw_tx(&raw, None),
        Err(WalletError::InvalidTransaction)
    );
}

#[test]
fn header_chain_enforces_two_hour_future_time_bound() {
    let gen = Checkpoint::genesis(WalletNetwork::Regtest);
    let mut chain = HeaderChain::new(gen).unwrap();
    let now = u64::from(gen.time) + 1_000;
    let mut hdr = Header {
        version: BlockVersion::ONE,
        prev_blockhash: gen.hash,
        merkle_root: TxMerkleNode::all_zeros(),
        time: (now + 7_201) as u32,
        bits: CompactTarget::from_consensus(0x207f_ffff),
        nonce: 0,
    };
    while hdr.validate_pow(hdr.target()).is_err() {
        hdr.nonce = hdr.nonce.wrapping_add(1);
    }
    let too_far: [u8; 80] = serialize(&hdr).try_into().unwrap();
    assert_eq!(
        chain.apply_headers_at_time(1, &[too_far], Some(now)),
        Err(WalletError::InvalidHeader)
    );
    hdr.time = (now + 7_200) as u32;
    while hdr.validate_pow(hdr.target()).is_err() {
        hdr.nonce = hdr.nonce.wrapping_add(1);
    }
    let at_edge: [u8; 80] = serialize(&hdr).try_into().unwrap();
    assert!(chain
        .apply_headers_at_time(1, &[at_edge], Some(now))
        .is_ok());
}
