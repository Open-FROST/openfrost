//! This crate implements the stateless foundation of the watch-only Bitcoin wallet engine.
//!
//! It parses public descriptors, derives bounded BIP-32 addresses, verifies raw transactions, and
//! validates Proof-of-Work block header chains. It also parses and formats exact amounts and fee
//! rates. It holds no wallet state, labels, snapshots, or chain sync.
//!
//! # Security boundaries
//!
//! The crate holds no private keys or seeds and refuses secret key material on descriptor input.
//! Every raw transaction passes consensus decoding, CVE-2017-12842 64-byte base-size refusal,
//! txid verification, and `MAX_MONEY` checks before the crate wraps it as `VerifiedTx`.
//!
//! # Privacy in logs
//!
//! Error variants never echo private keys, descriptors, addresses, or user labels. Sensitive
//! types implement custom redacted `Debug` formatting.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod checksum;
mod derive;
mod descriptor;
mod error;
mod header_chain;
mod network;
mod tx_verify;
mod units;

pub use checksum::{
    attach_descriptor_checksum, compute_descriptor_checksum, strip_and_verify_checksum,
};
pub use derive::{
    AddressOwnership, DerivationState, DEFAULT_GAP_LIMIT, MAX_DERIVED_PER_KEYCHAIN, MAX_GAP_LIMIT,
};
pub use descriptor::{KeychainKind, ScriptKind, WalletDescriptor};
pub use error::WalletError;
pub use header_chain::{
    expected_retarget_bits, Checkpoint, HeaderChain, ReorgInfo, DIFFICULTY_INTERVAL,
    PRIOR_TIMES_LEN,
};
pub use network::WalletNetwork;
pub use tx_verify::{
    bitcoin_block_hash_to_core, bitcoin_txid_to_core, bitcoin_txid_to_electrum,
    core_block_hash_to_bitcoin, core_txid_to_bitcoin, electrum_txid_to_bitcoin, verify_raw_tx,
    VerifiedTx, MAX_RAW_TX_BYTES,
};
pub use units::{
    format_btc, format_sats, parse_amount, parse_btc_to_sats, parse_sats, AmountUnit, FeeRate,
    COINBASE_MATURITY, MAX_MONEY, MAX_SANE_FEERATE_SAT_PER_KVB, SATS_PER_BTC,
};
