//! This module verifies raw Bitcoin transactions and converts wire hashes across crates.

use std::collections::BTreeSet;
use std::fmt;

use bitcoin::consensus::deserialize;
use bitcoin::hashes::Hash;
use bitcoin::{BlockHash, OutPoint, Transaction, Txid, Weight};

use crate::{WalletError, MAX_MONEY};

/// Maximum accepted raw serialized transaction allocation size (4 MiB).
pub const MAX_RAW_TX_BYTES: usize = 4 * 1024 * 1024;

/// Maximum consensus non-witness stripped transaction size (`MAX_BLOCK_WEIGHT / 4`).
const MAX_TX_BASE_SIZE: usize = 1_000_000;

/// Non-witness serialized transaction length banned by CVE-2017-12842 Merkle node ambiguity.
const FORBIDDEN_BASE_SIZE: usize = 64;

/// Unforgeable consensus-verified Bitcoin transaction wrapper.
///
/// Only [`verify_raw_tx`] constructs this type after checking exact consensus decoding,
/// `tx.base_size() != 64`, `tx.compute_txid()`, non-empty inputs and outputs, duplicate inputs,
/// and cumulative `MAX_MONEY`.
#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedTx {
    txid: Txid,
    tx: Transaction,
    raw: Vec<u8>,
}

impl fmt::Debug for VerifiedTx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifiedTx")
            .field("txid", &self.txid)
            .field("raw_len", &self.raw.len())
            .finish()
    }
}

impl VerifiedTx {
    /// `txid` returns the verified non-witness transaction hash (`compute_txid()`).
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    /// `transaction` borrows the decoded `bitcoin::Transaction`.
    pub fn transaction(&self) -> &Transaction {
        &self.tx
    }

    /// `raw_bytes` borrows the exact consensus-serialized transaction bytes.
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw
    }

    /// `is_coinbase` reports whether this transaction is a block coinbase transaction.
    pub fn is_coinbase(&self) -> bool {
        self.tx.is_coinbase()
    }

    /// `vsize` returns the transaction virtual size in vbytes.
    pub fn vsize(&self) -> u64 {
        self.tx.vsize() as u64
    }

    /// `weight_wu` returns the transaction weight in weight units.
    pub fn weight_wu(&self) -> u64 {
        self.tx.weight().to_wu()
    }
}

/// `verify_raw_tx` decodes and validates `raw_tx` before wrapping it as [`VerifiedTx`].
///
/// The check enforces exact consensus decoding without trailing bytes, rejects any transaction
/// whose non-witness `base_size()` equals 64 bytes (CVE-2017-12842), refuses duplicate input
/// outpoints and output sums above [`MAX_MONEY`], and checks `tx.compute_txid()` against
/// `expected`.
///
/// # Errors
///
/// Malformed payloads return [`WalletError::InvalidTransaction`]. A 64-byte base transaction
/// returns [`WalletError::Forbidden64ByteTx`]. Output sums above [`MAX_MONEY`] return
/// [`WalletError::AmountOutOfRange`]. A mismatched txid returns [`WalletError::TxidMismatch`].
pub fn verify_raw_tx(raw_tx: &[u8], expected: Option<Txid>) -> Result<VerifiedTx, WalletError> {
    if raw_tx.is_empty() || raw_tx.len() > MAX_RAW_TX_BYTES {
        return Err(WalletError::InvalidTransaction);
    }
    let tx: Transaction = deserialize(raw_tx).map_err(|_| WalletError::InvalidTransaction)?;
    let base_size = tx.base_size();
    if base_size == FORBIDDEN_BASE_SIZE {
        return Err(WalletError::Forbidden64ByteTx);
    }
    if base_size > MAX_TX_BASE_SIZE || tx.weight() > Weight::MAX_BLOCK {
        return Err(WalletError::InvalidTransaction);
    }
    if tx.input.is_empty() || tx.output.is_empty() {
        return Err(WalletError::InvalidTransaction);
    }
    check_inputs_and_outputs(&tx)?;
    let txid = tx.compute_txid();
    if let Some(want) = expected {
        if txid != want {
            return Err(WalletError::TxidMismatch);
        }
    }
    Ok(VerifiedTx {
        txid,
        tx,
        raw: raw_tx.to_vec(),
    })
}

/// Refuses invalid coinbase scripts, null non-coinbase inputs, duplicate inputs, and sums over
/// `MAX_MONEY`.
fn check_inputs_and_outputs(tx: &Transaction) -> Result<(), WalletError> {
    if tx.is_coinbase() {
        let len = tx.input[0].script_sig.len();
        if !(2..=100).contains(&len) {
            return Err(WalletError::InvalidTransaction);
        }
    } else {
        let mut seen = BTreeSet::<OutPoint>::new();
        for input in &tx.input {
            if input.previous_output.is_null() || !seen.insert(input.previous_output) {
                return Err(WalletError::InvalidTransaction);
            }
        }
    }
    check_outputs_sum(tx)
}

fn check_outputs_sum(tx: &Transaction) -> Result<(), WalletError> {
    let mut total_sats = 0u64;
    for output in &tx.output {
        let value = output.value.to_sat();
        if value > MAX_MONEY {
            return Err(WalletError::AmountOutOfRange);
        }
        total_sats = total_sats
            .checked_add(value)
            .ok_or(WalletError::AmountOutOfRange)?;
        if total_sats > MAX_MONEY {
            return Err(WalletError::AmountOutOfRange);
        }
    }
    Ok(())
}

/// `core_txid_to_bitcoin` converts an `ofw_core_rpc::Txid` into `bitcoin::Txid`.
pub fn core_txid_to_bitcoin(txid: ofw_core_rpc::Txid) -> Txid {
    Txid::from_byte_array(*txid.as_internal_bytes())
}

/// `bitcoin_txid_to_core` converts a `bitcoin::Txid` into `ofw_core_rpc::Txid`.
pub fn bitcoin_txid_to_core(txid: Txid) -> ofw_core_rpc::Txid {
    ofw_core_rpc::Txid::from_internal_bytes(txid.to_byte_array())
}

/// `core_block_hash_to_bitcoin` converts an `ofw_core_rpc::BlockHash` into `bitcoin::BlockHash`.
pub fn core_block_hash_to_bitcoin(hash: ofw_core_rpc::BlockHash) -> BlockHash {
    BlockHash::from_byte_array(*hash.as_internal_bytes())
}

/// `bitcoin_block_hash_to_core` converts a `bitcoin::BlockHash` into `ofw_core_rpc::BlockHash`.
pub fn bitcoin_block_hash_to_core(hash: BlockHash) -> ofw_core_rpc::BlockHash {
    ofw_core_rpc::BlockHash::from_internal_bytes(hash.to_byte_array())
}

/// `electrum_txid_to_bitcoin` converts an `ofw_electrum::Txid` into `bitcoin::Txid`.
pub fn electrum_txid_to_bitcoin(txid: ofw_electrum::Txid) -> Txid {
    Txid::from_byte_array(*txid.as_bytes())
}

/// `bitcoin_txid_to_electrum` converts a `bitcoin::Txid` into `ofw_electrum::Txid`.
pub fn bitcoin_txid_to_electrum(txid: Txid) -> ofw_electrum::Txid {
    ofw_electrum::Txid::from_bytes(txid.to_byte_array())
}
