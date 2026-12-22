//! Build and review version 0 PSBTs for one-key Taproot wallets.
//!
//! [`build`] preserves the selector's input and payment order. [`Export`]
//! provides file bytes, clipboard text and an animated QR encoder.
//! [`Outside`] reserves fresh wallet outputs on first import from another app.
//! [`Import`] checks an existing draft against the wallet's coins, address history
//! and reservations. A payment to a wallet receive address requires an active
//! index reservation for this draft in [`AddressHistory::reserved_receives`].
//! Repeat [`Import::check_outputs`] with current records.
//! Show every [`Warning`] and payment in [`Review`] before requesting signatures.
//!
//! [`Reviewed::finalize`] verifies default-sighash wallet signatures and
//! returns an [`Extraction`]. Mixed transactions require a mempool acceptance
//! test before broadcast. This crate holds no signing keys and never broadcasts.

#![forbid(unsafe_code)]
#![deny(missing_docs, clippy::disallowed_types)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented,
        clippy::indexing_slicing
    )
)]

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::{OutPoint, Transaction, Txid};
use ofw_select::Coin;
use ofw_wallet::{verify_raw_tx, KeychainKind, MAX_MONEY};

mod addresses;
mod build;
mod error;
mod export;
mod extraction;
mod finalize;
mod import;
mod keys;
mod outside;
mod review;
mod wire;

pub use addresses::{AddressHistory, ChangeReservation};
pub use build::build;
pub use error::Error;
pub use export::Export;
pub use extraction::{Extraction, Finalized, MempoolResult, NeedsMempoolTest};
pub use outside::Outside;
pub use review::{Change, Import, Payment, Review, Reviewed, Warning};
pub use wire::{MAX_BASE64_BYTES, MAX_PSBT_BYTES};

/// An output eligible for review from the trusted wallet snapshot, with its descriptor location.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WalletCoin {
    /// Outpoint in wire order, value in satoshis and local spend policy.
    pub coin: Coin,
    /// Receive or change branch.
    pub keychain: KeychainKind,
    /// Child within this branch.
    pub index: u32,
}

type Result<T> = std::result::Result<T, Error>;
type Inventory = BTreeMap<OutPoint, WalletCoin>;

fn outpoint(coin: Coin) -> OutPoint {
    OutPoint {
        txid: Txid::from_byte_array(coin.outpoint.txid),
        vout: coin.outpoint.vout,
    }
}

fn inventory(coins: &[WalletCoin]) -> Result<Inventory> {
    let mut entries = Inventory::new();
    for entry in coins {
        if entries.insert(outpoint(entry.coin), *entry).is_some() {
            return Err(Error::DuplicateCoin);
        }
    }
    Ok(entries)
}

fn add(total: u64, amount: u64) -> Result<u64> {
    total
        .checked_add(amount)
        .filter(|sum| *sum <= MAX_MONEY)
        .ok_or(Error::Amount)
}

fn fee(tx: &Transaction, total: u64) -> Result<u64> {
    total.checked_sub(output_total(tx)?).ok_or(Error::Amount)
}

fn output_total(tx: &Transaction) -> Result<u64> {
    verify_raw_tx(&serialize(tx), None).map_err(|_| Error::Transaction)?;
    tx.output
        .iter()
        .try_fold(0, |sum, o| add(sum, o.value.to_sat()))
}

const SIGNATURE_BYTES: usize = 64;

// Use transaction serialization so CompactSize and witness overhead follow bitcoin.
fn signed_weight(tx: &Transaction) -> u64 {
    let mut signed = tx.clone();
    for input in &mut signed.input {
        input.witness.push([0; SIGNATURE_BYTES]);
    }
    signed.weight().to_wu()
}
