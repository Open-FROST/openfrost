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
//!   `ofw-http` holds the header on `Request` until the exchange finishes. It also keeps the
//!   serialized request head in a separate `Secret` that wipes before sending the body.
//!
//! **Limits.** Operating system page caches, kernel socket buffers, compiler registers, and stack
//! slots stay outside this crate's wipe guarantees. JSON request and response bodies hold plain
//! strings, so callers must import only watch-only public descriptors.
//!
//! # Pruned nodes
//!
//! Bitcoin Core's `importdescriptors` resolves `"now"` to the chain tip median-time-past and
//! applies its two-hour `TIMESTAMP_WINDOW` during rescan. Sending `"now"` avoids scanning from an
//! older birthday timestamp. The client then runs `rescanblockchain` from an exact block height
//! chosen against the node's prune height. Reading raw wallet transactions through the watch-only
//! wallet endpoint succeeds even after Bitcoin Core prunes the containing block.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod amount;
mod auth;
mod client;
mod cookie_open;
mod descriptors;
mod error;
mod import_codec;
mod parse;
mod parse_tx;
mod rescan;
mod rescan_ops;
mod rpc;
mod transport;
mod tx_types;
mod types;
mod wallet_ops;

pub use amount::{parse_feerate_sat_per_kvb, parse_sats_i64, parse_sats_u64, MAX_MONEY};
pub use auth::{AuthSource, RpcAuth};
pub use client::CoreRpcClient;
pub use descriptors::ListedDescriptor;
pub use error::{ChainNetwork, CoreRpcError};
pub use rpc::{encode_wallet_path, RpcLimits};
pub use transport::{Connector, DeadlineStream, TcpConnector};
pub use tx_types::{
    CoreUtxo, FeeEstimate, FeeMode, SinceBlock, TxCategory, WalletTxEntry, WalletTxRaw,
};
pub use types::{
    BlockHash, ChainInfo, ImportDescriptor, ImportResult, ImportTimestamp, PrunePolicy, ScanStart,
    Txid,
};
