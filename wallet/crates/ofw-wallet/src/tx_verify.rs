//! This module verifies raw Bitcoin transactions.

use std::collections::BTreeSet;
use std::fmt;

use bitcoin::consensus::deserialize;
use bitcoin::{OutPoint, Transaction, Txid, Weight};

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
/// History uses this structure check even for outputs the wallet refuses to pay.
/// The check requires exact consensus decoding without trailing bytes. It rejects a transaction
/// whose non-witness `base_size()` equals 64 bytes (CVE-2017-12842). It refuses duplicate input
/// outpoints and output sums above [`MAX_MONEY`], and it compares `tx.compute_txid()` with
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
    verify_decoded(raw_tx, tx, expected)
}

fn verify_decoded(
    raw_tx: &[u8],
    tx: Transaction,
    expected: Option<Txid>,
) -> Result<VerifiedTx, WalletError> {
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
    // Lengths in the wire format can exceed usize on narrow targets.
    let raw = bitcoin::consensus::serialize(&tx);
    if raw != raw_tx {
        return Err(WalletError::InvalidTransaction);
    }
    let txid = tx.compute_txid();
    if let Some(want) = expected {
        if txid != want {
            return Err(WalletError::TxidMismatch);
        }
    }
    Ok(VerifiedTx { txid, tx, raw })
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

#[test]
fn rejects_a_script_length_truncated_to_zero_by_a_narrow_decoder() {
    use bitcoin::consensus::encode::{serialize, VarInt};
    use bitcoin::constants::genesis_block;
    use bitcoin::{Network, ScriptBuf};

    let mut tx = genesis_block(Network::Regtest).txdata.remove(0);
    tx.input[0].previous_output.vout = 0;
    tx.input[0].script_sig = ScriptBuf::new();
    let mut raw = serialize(&tx);
    let script_length = serialize(&tx.version).len()
        + serialize(&VarInt(1)).len()
        + serialize(&tx.input[0].previous_output).len();
    assert_eq!(raw[script_length], 0);
    raw.splice(
        script_length..=script_length,
        serialize(&VarInt(1u64 << u32::BITS)),
    );
    // Supply the transaction a 32-bit decoder sees after narrowing the CompactSize.
    assert_eq!(
        verify_decoded(&raw, tx, None),
        Err(WalletError::InvalidTransaction)
    );
    assert_eq!(
        verify_raw_tx(&raw, None),
        Err(WalletError::InvalidTransaction)
    );
}
