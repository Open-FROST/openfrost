//! This crate speaks Electrum protocol v1.4 JSON-RPC over TCP or `ofw-tls`.
//!
//! Pure-Rust modules compute Electrum scripthashes, verify Bitcoin Merkle SPV inclusion proofs,
//! parse BTC fee rates without floating-point arithmetic and multiplex newline JSON-RPC streams.
//! TCP and `ofw-tls` transports enforce aggregate deadlines and complete TOFU pin checks before
//! sending any JSON-RPC messages.
//!
//! # SPV verification boundary
//!
//! [`verify_merkle_root`] checks that a transaction hash sits in a block header's Merkle root,
//! rejecting out-of-range positions, CVE-2012-2459 duplicate subtrees and tree nodes with the shape
//! of a 64-byte transaction. Header bytes from
//! `subscribe_headers` and `block_headers` are untrusted wire data. The wallet engine must verify
//! Proof of Work and chain linkage from a trusted checkpoint or genesis before calling
//! [`verify_merkle_root`].
//!
//! When fetching raw transactions, the wallet engine must parse the transaction, reject 64-byte
//! non-witness payloads (CVE-2017-12842) and verify `tx.compute_txid()` against the expected
//! [`Txid`]. Hashing raw SegWit or Taproot bytes with `SHA256d` computes the witness transaction
//! ID (`wtxid`) rather than the non-witness `txid`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod client;
mod deadline_tcp;
mod error;
mod fee;
mod merkle;
mod methods;
mod parse;
mod rpc_frame;
mod scripthash;
mod stream;
mod subs;
mod transport;
mod types;
mod wire;

pub use client::ElectrumClient;
pub use deadline_tcp::DeadlineTcp;
pub use error::ElectrumError;
pub use fee::parse_electrum_feerate_sat_per_kvb;
pub use merkle::{verify_merkle_root, MerkleProof, MAX_MERKLE_DEPTH};
pub use parse::{MAX_HEADERS_PER_CALL, MAX_RAW_TX_BYTES};
pub use scripthash::ScriptHash;
pub use stream::ElectrumStream;
pub use transport::{connect_transport, ElectrumEndpoint, ElectrumTlsPolicy, ElectrumTransport};
pub use types::{
    ElectrumLimits, ElectrumTimeouts, ElectrumUtxo, HeaderTip, HeadersChunk, HistoryItem,
    Notification, ScriptBalance, StatusHash, Txid, MAX_MONEY,
};
pub use wire::{LineStream, StreamTimeout};
