//! The wallet window takes its data from a single, platform-independent snapshot.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod fixtures;
mod snapshot;

pub use ofw_ui::{NetworkKind, SignerPresence, SignerTransport};
pub use snapshot::{Balance, Coin, Signer, SyncState, SyncStatus, Transaction, WalletSnapshot};

mod actions;
mod coins;
mod grid;
mod transactions;
mod window;
mod workspace;

pub use window::{replace_snapshot, wallet, MIN_SIZE, TITLE, WINDOW_SIZE};
