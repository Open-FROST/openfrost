//! This crate implements the watch-only Bitcoin wallet engine.
//!
//! It parses public descriptors, derives bounded BIP-32 addresses, verifies raw transactions, and
//! validates Proof-of-Work block header chains. It also parses and formats exact amounts and fee
//! rates, BIP-21 payment URIs, BIP-329 labels, and public wallet cards. Wallet state and canonical
//! snapshots share one set of checks. Network adapters are separate.
//!
//! # Security boundaries
//!
//! The crate holds no private keys or seeds. It refuses secret key material in descriptors, BIP-21
//! URIs, BIP-329 labels, and wallet cards.
//! [`verify_raw_tx`] decodes each transaction and requires its canonical consensus serialization
//! to match the input byte for byte. It rejects a 64-byte base size (CVE-2017-12842), checks
//! the expected txid when supplied and enforces `MAX_MONEY` before returning a [`VerifiedTx`].
//! [`StoredTx::spv_confirmed`] checks a Merkle proof against a [`HeaderChain`] before it records
//! a proven confirmation.
//!
//! # Privacy in logs
//!
//! Error variants never echo private keys, descriptors, addresses, or user labels. Sensitive
//! types implement custom redacted `Debug` formatting.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bip21;
mod bip329;
mod card;
mod checksum;
mod derive;
mod descriptor;
mod error;
mod header_chain;
mod network;
mod pay;
mod screen;
mod state;
mod sync;
mod text;
mod tx_verify;
mod units;

pub use bip21::{Bip21Uri, MAX_BIP21_LEN};
pub use bip329::{
    Bip329Record, Bip329Type, LabelStore, MAX_BIP329_BYTES, MAX_BIP329_RECORDS, MAX_LABEL_BYTES,
    MAX_ORIGIN_BYTES,
};
pub use card::{CardSigner, WalletCard, MAX_CARD_BYTES, MAX_CARD_SIGNERS, WALLET_CARD_VERSION};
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
pub use ofw_script_policy;
pub use pay::{check_payable, refuse_unsafe_outputs, PayRefusal};
pub use screen::{refuse_secret as screen_plain_input, screen_input, INPUT_DECODERS};
pub use state::{
    AnchorProvenance, Balance, NonCanonicalReason, SpvProof, StoredTx, TxAnchor, TxSummary,
    WalletState, WalletStore, WalletUtxo, MAX_SNAPSHOT_BYTES, SNAPSHOT_VERSION,
};
pub use sync::{SyncReport, SyncUpdate, SyncWarning, DEFAULT_MAX_UNTRUSTED_BYTES};
pub use tx_verify::{verify_raw_tx, VerifiedTx, MAX_RAW_TX_BYTES};
pub use units::{
    format_btc, format_sats, parse_amount, parse_btc_to_sats, parse_sats, AmountUnit, FeeRate,
    COINBASE_MATURITY, MAX_MONEY, MAX_SANE_FEERATE_SAT_PER_KVB, SATS_PER_BTC,
};
