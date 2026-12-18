use bitcoin::block::{Header, Version};
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::{
    absolute, transaction, Amount, BlockHash, OutPoint, ScriptBuf, Transaction, TxIn, TxMerkleNode,
    TxOut, Txid,
};

use crate::*;

pub(super) const NET: WalletNetwork = WalletNetwork::Regtest;
pub(super) const MIB: usize = 1024 * 1024;
const DESCRIPTOR: &str =
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)";

pub(super) fn wallet() -> WalletState {
    let desc = WalletDescriptor::parse(DESCRIPTOR, NET).unwrap();
    WalletState::new(
        DerivationState::new(desc, 1).unwrap(),
        1,
        Checkpoint::genesis(NET),
    )
    .unwrap()
}

pub(super) fn hash(tag: u8) -> BlockHash {
    BlockHash::from_byte_array([tag; 32])
}

pub(super) fn prev(tag: u8) -> OutPoint {
    OutPoint::new(Txid::from_byte_array([tag; 32]), 0)
}

pub(super) fn own() -> ScriptBuf {
    wallet()
        .derivation()
        .script_at(KeychainKind::External, 0)
        .unwrap()
}

pub(super) fn payment(
    inputs: &[OutPoint],
    value: u64,
    script: ScriptBuf,
    padding: usize,
) -> VerifiedTx {
    let mut tx = Transaction {
        version: transaction::Version::TWO,
        lock_time: absolute::LockTime::ZERO,
        input: inputs
            .iter()
            .map(|&previous_output| TxIn {
                previous_output,
                ..TxIn::default()
            })
            .collect(),
        output: vec![TxOut {
            value: Amount::from_sat(value),
            script_pubkey: script,
        }],
    };
    if tx.is_coinbase() {
        tx.input[0].script_sig = ScriptBuf::from_bytes(vec![1, 1]);
    }
    if padding > 0 {
        tx.input[0].witness.push(vec![0; padding]);
    }
    verify_raw_tx(&serialize(&tx), None).unwrap()
}

pub(super) fn received(tag: u8) -> VerifiedTx {
    payment(&[prev(tag)], 100, own(), 0)
}

pub(super) fn first(tx: &VerifiedTx) -> OutPoint {
    OutPoint::new(tx.txid(), 0)
}

pub(super) fn confirmed(tx: VerifiedTx, height: u64) -> StoredTx {
    StoredTx::core_confirmed(tx, height, hash(height as u8))
}

pub(super) fn core(height: u64, txs: Vec<StoredTx>) -> SyncUpdate {
    SyncUpdate::core((height, hash(height as u8)), txs)
}

pub(super) fn pending(tx: VerifiedTx) -> StoredTx {
    StoredTx::pending(tx, true, false)
}

pub(super) fn roundtrip(state: &WalletState) -> WalletState {
    let bytes = state.to_snapshot_bytes();
    assert!(bytes.len() <= MAX_SNAPSHOT_BYTES);
    let restored = WalletState::from_snapshot_bytes(&bytes, state.network()).unwrap();
    assert!(restored.to_snapshot_bytes() == bytes);
    assert_eq!(restored.balance(), state.balance());
    assert_eq!(restored.utxos(), state.utxos());
    assert_eq!(restored.transactions(), state.transactions());
    assert_eq!(restored.header_chain(), state.header_chain());
    assert_eq!(restored.labels(), state.labels());
    restored
}

pub(super) fn chain(length: u64, start: u32) -> HeaderChain {
    let cp = Checkpoint::genesis(NET);
    let mut headers = HeaderChain::new(cp);
    let mut prev = cp.hash();
    let mut raw = Vec::new();
    for offset in 0..length as u32 {
        let mut h = Header {
            version: Version::ONE,
            prev_blockhash: prev,
            merkle_root: TxMerkleNode::all_zeros(),
            time: cp.time() + start + offset,
            bits: cp.bits(),
            nonce: 0,
        };
        while h.validate_pow(h.target()).is_err() {
            h.nonce += 1;
        }
        prev = h.block_hash();
        raw.push(serialize(&h).try_into().unwrap());
    }
    headers.apply_headers(1, &raw).unwrap();
    headers
}

pub(super) fn proved(tx: VerifiedTx, headers: &HeaderChain, height: u64) -> StoredTx {
    let mut entry = StoredTx::core_confirmed(tx, height, headers.hash_at(height).unwrap());
    entry.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 2 };
    entry
}
