use bitcoin::consensus::serialize;
use bitcoin::constants::genesis_block;
use bitcoin::OutPoint;

use super::fixtures::*;
use crate::*;

const BLOCK: u64 = 2;
const TIP: u64 = 3;

/// Returns the transactions of one block, the coinbase first.
fn block(count: u8) -> Vec<VerifiedTx> {
    let coinbase = payment(&[OutPoint::null()], 50, own(), 0);
    let payments = (1..count).map(received);
    std::iter::once(coinbase).chain(payments).collect()
}

fn refuse(tx: &VerifiedTx, proof: &SpvProof, chain: &HeaderChain) {
    assert_eq!(
        StoredTx::spv_confirmed(tx.clone(), proof, chain),
        Err(WalletError::InvalidMerkleProof)
    );
}

#[test]
fn every_position_of_a_block_confirms_and_survives_a_reload() {
    for count in 1..=9 {
        let txs = block(count);
        let headers = chain_of(TIP, 1, &[(BLOCK, &txs)]);
        let records: Vec<_> = (0..txs.len())
            .map(|i| {
                let proof = spv(&headers, BLOCK, &txs, i);
                StoredTx::spv_confirmed(txs[i].clone(), &proof, &headers).unwrap()
            })
            .collect();
        let mut state = wallet();
        state
            .apply_sync_update(SyncUpdate::headers(headers.clone(), TIP, records))
            .unwrap();
        let state = roundtrip(&state);
        for (i, tx) in txs.iter().enumerate() {
            let anchor = TxAnchor {
                height: BLOCK,
                block_hash: headers.hash_at(BLOCK).unwrap(),
                provenance: AnchorProvenance::SpvVerified { tx_index: i as u64 },
            };
            assert_eq!(state.txs()[&tx.txid()].anchor(), Some(anchor));
        }
        assert_eq!(state.balance().confirmed_sats, 100 * u64::from(count - 1));
        assert_eq!(state.balance().immature_sats, 50);
    }
}

/// One good proof for `txs[4]`, and a second block that holds only `other`.
struct Good {
    headers: HeaderChain,
    txs: Vec<VerifiedTx>,
    other: VerifiedTx,
    proof: SpvProof,
}

fn good() -> Good {
    let (txs, other) = (block(6), received(9));
    let headers = chain_of(TIP, 1, &[(1, std::slice::from_ref(&other)), (BLOCK, &txs)]);
    let proof = spv(&headers, BLOCK, &txs, 4);
    StoredTx::spv_confirmed(txs[4].clone(), &proof, &headers).unwrap();
    Good {
        headers,
        txs,
        other,
        proof,
    }
}

#[test]
fn a_proof_must_match_the_position_and_the_transaction() {
    let good = good();
    // The last two transactions pair with themselves on the second level, so 6 is a duplicate.
    for tx_index in [0, 3, 5, 6, 8, u64::MAX] {
        let proof = SpvProof {
            tx_index,
            ..good.proof.clone()
        };
        refuse(&good.txs[4], &proof, &good.headers);
    }
    for other in [&good.txs[3], &good.other] {
        refuse(other, &good.proof, &good.headers);
    }
}

#[test]
fn a_proof_must_match_the_block() {
    let good = good();
    let header = |h| *good.headers.header_bytes_at(h).unwrap();
    for (height, bytes) in [
        (1, header(BLOCK)),
        (BLOCK, header(1)),
        (1, header(1)),
        (TIP + 1, header(BLOCK)),
        (u64::MAX, header(BLOCK)),
    ] {
        let proof = SpvProof {
            height,
            header: bytes,
            ..good.proof.clone()
        };
        refuse(&good.txs[4], &proof, &good.headers);
    }
    // A header with another root is no longer the block that the chain verified.
    let mut forged = SpvProof {
        tx_index: 0,
        branch: vec![],
        ..good.proof
    };
    forged.header[36..68].copy_from_slice(&header(1)[36..68]);
    refuse(&good.other, &forged, &good.headers);
}

#[test]
fn a_proof_must_match_the_root() {
    let good = good();
    for level in 0..good.proof.branch.len() {
        let mut proof = good.proof.clone();
        proof.branch[level][0] ^= 1;
        refuse(&good.txs[4], &proof, &good.headers);
        proof.branch.remove(level);
        refuse(&good.txs[4], &proof, &good.headers);
    }
}

#[test]
fn the_commit_binds_position_zero_to_the_coinbase() {
    let coinbase = payment(&[OutPoint::null()], 50, own(), 0);
    for txs in [[received(1), received(2)], [received(1), coinbase]] {
        let headers = chain_of(TIP, 1, &[(BLOCK, &txs)]);
        let bad = usize::from(txs[1].is_coinbase());
        let proof = spv(&headers, BLOCK, &txs, bad);
        let record = StoredTx::spv_confirmed(txs[bad].clone(), &proof, &headers).unwrap();
        let mut state = wallet();
        assert_eq!(
            state.apply_sync_update(SyncUpdate::headers(headers, TIP, vec![record])),
            Err(WalletError::InvalidTransaction)
        );
        assert!(state.txs().is_empty());
    }
}

#[test]
fn a_checkpoint_block_needs_its_raw_header_and_a_lower_block_has_no_proof() {
    let cp = DIFFICULTY_INTERVAL;
    let (below, at) = ([received(1)], block(2));
    let full = chain_of(cp + 2, 1, &[(cp - 1, &below), (cp, &at)]);
    let headers = chain_from(&full, cp);
    refuse(&below[0], &spv(&full, cp - 1, &below, 0), &headers);
    // The chain keeps only the hash of its checkpoint, so the adapter fetches the header.
    assert_eq!(headers.header_bytes_at(cp), None);
    let proof = spv(&full, cp, &at, 1);
    let header = *full.header_bytes_at(cp + 1).unwrap();
    refuse(
        &at[1],
        &SpvProof {
            header,
            ..proof.clone()
        },
        &headers,
    );
    let record = StoredTx::spv_confirmed(at[1].clone(), &proof, &headers).unwrap();
    let start = wallet();
    let mut state = WalletState::new(start.derivation().clone(), 1, headers.checkpoint()).unwrap();
    state
        .apply_sync_update(SyncUpdate::headers(headers, 1, vec![record]))
        .unwrap();
    assert_eq!(roundtrip(&state).balance().confirmed_sats, 100);
}

#[test]
fn a_proof_dies_with_the_block_that_a_fork_replaced() {
    let txs = block(3);
    let old = chain_of(TIP, 1, &[(BLOCK, &txs)]);
    let new = chain_of(TIP + 1, 2, &[(TIP, &txs)]);
    let proof = spv(&old, BLOCK, &txs, 1);
    let stale = StoredTx::spv_confirmed(txs[1].clone(), &proof, &old).unwrap();
    refuse(&txs[1], &proof, &new);
    let mut state = wallet();
    state
        .apply_sync_update(SyncUpdate::headers(old, TIP, vec![stale.clone()]))
        .unwrap();
    let before = state.to_snapshot_bytes();
    // The record outlives its chain, but no commit accepts it with another one.
    for update in [
        SyncUpdate::headers(new.clone(), TIP, vec![stale.clone()]),
        SyncUpdate::core_reorg(new.tip(), 0, vec![stale]),
    ] {
        assert_eq!(
            state.apply_sync_update(update),
            Err(WalletError::InvalidTransaction)
        );
        assert_eq!(state.to_snapshot_bytes(), before);
    }
    let again = StoredTx::spv_confirmed(txs[1].clone(), &spv(&new, TIP, &txs, 1), &new).unwrap();
    state
        .apply_sync_update(SyncUpdate::headers(new, TIP, vec![again.clone()]))
        .unwrap();
    assert_eq!(roundtrip(&state).txs()[&txs[1].txid()], again);
}

#[test]
fn a_core_batch_takes_no_fresh_proof_but_a_proof_upgrades_its_confirmation() {
    let txs = block(3);
    let headers = chain_of(TIP, 1, &[(BLOCK, &txs)]);
    let proof = spv(&headers, BLOCK, &txs, 2);
    let proved = StoredTx::spv_confirmed(txs[2].clone(), &proof, &headers).unwrap();
    let block_hash = headers.hash_at(BLOCK).unwrap();
    let reported = StoredTx::core_confirmed(txs[2].clone(), BLOCK, block_hash);
    let mut state = wallet();
    assert_eq!(
        state.apply_sync_update(SyncUpdate::core(headers.tip(), vec![proved.clone()])),
        Err(WalletError::InvalidTransaction)
    );
    state
        .apply_sync_update(SyncUpdate::core(headers.tip(), vec![reported.clone()]))
        .unwrap();
    let mut state = roundtrip(&state);
    state
        .apply_sync_update(SyncUpdate::headers(
            headers.clone(),
            TIP,
            vec![proved.clone()],
        ))
        .unwrap();
    let mut state = roundtrip(&state);
    state
        .apply_sync_update(SyncUpdate::core(headers.tip(), vec![reported]))
        .unwrap();
    assert_eq!(roundtrip(&state).txs()[&txs[2].txid()], proved);
}

#[test]
fn a_tree_node_that_decodes_as_a_transaction_proves_nothing() {
    let mut small = bitcoin::Transaction {
        version: bitcoin::transaction::Version::TWO,
        lock_time: bitcoin::absolute::LockTime::ZERO,
        input: vec![bitcoin::TxIn::default()],
        output: vec![bitcoin::TxOut {
            value: bitcoin::Amount::MAX_MONEY,
            script_pubkey: bitcoin::ScriptBuf::new(),
        }],
    };
    for script in 0..=4 {
        small.input[0].script_sig = vec![0x51; script].into();
        small.output[0].script_pubkey = vec![0x51; 4 - script].into();
        let raw = bitcoin::consensus::serialize(&small);
        let (left, right) = raw.split_at(32);
        let (left, right) = (left.try_into().unwrap(), right.try_into().unwrap());
        assert_eq!(ofw_merkle::merkle_root(left, &[right], 0), None);
        assert_eq!(ofw_merkle::merkle_root(right, &[left], 1), None);
    }
}

#[test]
fn the_genesis_block_confirms_nothing() {
    let genesis = genesis_block(NET.to_bitcoin_network());
    let reward = verify_raw_tx(&serialize(&genesis.txdata[0]), None).unwrap();
    let headers = chain(1, 1);
    let proof = spv(&headers, 0, std::slice::from_ref(&reward), 0);
    refuse(&reward, &proof, &headers);
}
