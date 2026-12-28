use bitcoin::block::{Header, Version};
use bitcoin::consensus::{deserialize, serialize};
use bitcoin::hashes::Hash;
use bitcoin::merkle_tree::calculate_root;
use bitcoin::{
    absolute, transaction, Amount, BlockHash, OutPoint, ScriptBuf, Transaction, TxIn, TxMerkleNode,
    TxOut, Txid,
};

use crate::*;

pub(crate) const NET: WalletNetwork = WalletNetwork::Regtest;
pub(crate) const MIB: usize = 1024 * 1024;
const DESCRIPTOR: &str =
    "tr([deadbeef]79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)";

pub(crate) fn wallet() -> WalletState {
    let desc = WalletDescriptor::parse(DESCRIPTOR, NET).unwrap();
    WalletState::new(
        DerivationState::new(desc, 1).unwrap(),
        1,
        Checkpoint::genesis(NET),
    )
    .unwrap()
}

pub(crate) fn hash(tag: u8) -> BlockHash {
    BlockHash::from_byte_array([tag; 32])
}

pub(crate) fn prev(tag: u8) -> OutPoint {
    OutPoint::new(Txid::from_byte_array([tag; 32]), 0)
}

pub(crate) fn own() -> ScriptBuf {
    wallet()
        .derivation()
        .script_at(KeychainKind::External, 0)
        .unwrap()
}

pub(crate) fn payment(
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

pub(crate) fn received(tag: u8) -> VerifiedTx {
    payment(&[prev(tag)], 100, own(), 0)
}

pub(crate) fn first(tx: &VerifiedTx) -> OutPoint {
    OutPoint::new(tx.txid(), 0)
}

pub(crate) fn confirmed(tx: VerifiedTx, height: u64) -> StoredTx {
    StoredTx::core_confirmed(tx, height, hash(height as u8))
}

pub(crate) fn core(height: u64, txs: Vec<StoredTx>) -> SyncUpdate {
    SyncUpdate::core((height, hash(height as u8)), txs)
}

pub(crate) fn pending(tx: VerifiedTx) -> StoredTx {
    StoredTx::pending(tx, true, false)
}

pub(crate) fn roundtrip(state: &WalletState) -> WalletState {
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

pub(crate) fn chain(length: u64, start: u32) -> HeaderChain {
    chain_of(length, start, &[])
}

/// Mines a chain in which each listed height holds a block of the given transactions.
pub(crate) fn chain_of(length: u64, start: u32, blocks: &[(u64, &[VerifiedTx])]) -> HeaderChain {
    let cp = Checkpoint::genesis(NET);
    let mut headers = HeaderChain::new(cp);
    let mut prev = cp.hash();
    let mut raw = Vec::new();
    for height in 1..=length {
        let block = blocks.iter().find(|(at, _)| *at == height);
        let mut h = Header {
            version: Version::ONE,
            prev_blockhash: prev,
            merkle_root: block.map_or(TxMerkleNode::all_zeros(), |(_, txs)| root(txs)),
            time: cp.time() + start + height as u32 - 1,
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

/// Starts the same chain at a later block, as an adapter does that begins at a checkpoint.
pub(crate) fn chain_from(headers: &HeaderChain, height: u64) -> HeaderChain {
    let header = |h| deserialize::<Header>(headers.header_bytes_at(h).unwrap()).unwrap();
    let first = height - PRIOR_TIMES_LEN as u64;
    let times = std::array::from_fn(|i| header(first + i as u64).time);
    let (at, hash) = (header(height), headers.hash_at(height).unwrap());
    let cp = Checkpoint::new(NET, height, hash, at.bits, at.time, times).unwrap();
    let raw: Vec<_> = (height + 1..=headers.tip().0)
        .map(|h| *headers.header_bytes_at(h).unwrap())
        .collect();
    let mut chain = HeaderChain::new(cp);
    chain.apply_headers(height + 1, &raw).unwrap();
    chain
}

pub(crate) fn root(txs: &[VerifiedTx]) -> TxMerkleNode {
    TxMerkleNode::from_raw_hash(
        calculate_root(txs.iter().map(|tx| tx.txid().to_raw_hash())).unwrap(),
    )
}

/// Builds the proof that an honest server returns for `txs[index]` of the block at `height`.
pub(crate) fn spv(
    headers: &HeaderChain,
    height: u64,
    txs: &[VerifiedTx],
    index: usize,
) -> SpvProof {
    let mut level: Vec<_> = txs.iter().map(|tx| tx.txid().to_raw_hash()).collect();
    let (mut at, mut branch) = (index, Vec::new());
    while level.len() > 1 {
        let sibling = level.get(at ^ 1).unwrap_or(&level[at]);
        branch.push(sibling.to_byte_array());
        let pairs = level.chunks(2);
        level = pairs
            .map(|p| calculate_root([p[0], p[p.len() - 1]].into_iter()).unwrap())
            .collect();
        at /= 2;
    }
    SpvProof {
        height,
        tx_index: index as u64,
        branch,
        header: *headers.header_bytes_at(height).unwrap(),
    }
}

pub(crate) fn proved(tx: VerifiedTx, headers: &HeaderChain, height: u64) -> StoredTx {
    let mut entry = StoredTx::core_confirmed(tx, height, headers.hash_at(height).unwrap());
    entry.anchor.as_mut().unwrap().provenance = AnchorProvenance::SpvVerified { tx_index: 2 };
    entry
}
