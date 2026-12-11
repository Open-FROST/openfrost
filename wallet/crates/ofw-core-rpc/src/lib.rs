//! This crate speaks Bitcoin Core JSON-RPC over `ofw-http` with wiped credentials and exact
//! fixed-point bitcoin amounts.
//!
//! Every bitcoin amount and fee rate parses directly from `ofw_json::Number::as_str` with integer
//! base-10 arithmetic, never through floating-point numbers.
//!
//! # Secrets in memory
//!
//! The crate handles three secret buffers.
//!
//! - **Cookie read buffer.** [`RpcAuth::read_cookie_file`] allocates one fixed-capacity 513-byte
//!   [`ofw_secret::Secret`] and reads `.cookie` straight into that buffer without reallocations.
//!   The buffer lives only for the duration of the call and wipes on drop on both success and
//!   failure.
//! - **Stored RPC credentials.** [`RpcAuth`] keeps the username and password in separate
//!   fixed-capacity `Secret` buffers until a cookie reload replaces them or the value drops.
//!   Replacing or dropping `RpcAuth` wipes both buffers.
//! - **HTTP Basic headers.** Each RPC request passes credentials to `ofw_http::Request::basic_auth`.
//!   `ofw-http` stores the encoded header and request head in `Secret` buffers. Those buffers wipe
//!   on drop and before writing the request body.
//!
//! **Limits.** Operating system page caches, kernel socket buffers, compiler registers, and stack
//! slots stay outside this crate's wipe guarantees. JSON request and response bodies hold plain
//! strings, so callers must import only watch-only public descriptors.
//!
//! # Pruned nodes
//!
//! Bitcoin Core's `importdescriptors` subtracts a two-hour timestamp window from Unix timestamps,
//! which can overshoot below `pruneheight` and fail a rescan. Wallet imports therefore send
//! `"now"` during descriptor import and then invoke `rescanblockchain` from an exact block height
//! chosen against the node's prune height. Reading raw wallet transactions through the watch-only
//! wallet endpoint succeeds even after Bitcoin Core prunes the containing block.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod amount;
mod auth;
mod client;
mod cookie_open;
mod error;
mod parse;
mod parse_tx;
mod rescan;
mod rpc;
mod transport;
mod types;
mod wallet_ops;

pub use amount::{parse_feerate_sat_per_kvb, parse_sats_i64, parse_sats_u64, MAX_MONEY};
pub use auth::{AuthSource, RpcAuth};
pub use client::CoreRpcClient;
pub use error::{ChainNetwork, CoreRpcError};
pub use rpc::{encode_wallet_path, RpcLimits};
pub use transport::{Connector, DeadlineStream, TcpConnector};
pub use types::{
    BlockHash, ChainInfo, CoreUtxo, FeeEstimate, FeeMode, ImportDescriptor, ImportResult,
    ImportTimestamp, PrunePolicy, ScanStart, Txid, WalletTxEntry, WalletTxRaw,
};
