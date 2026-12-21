//! The wallet window takes its data from a single, platform-independent snapshot.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod fixtures;
mod issuance;
mod snapshot;

pub use issuance::{
    Address, AddressState, Chain, Issuance, IssueError, RequestId, MAX_REQUEST_LABEL,
};

pub use ofw_ui::{NetworkKind, SignerPresence, SignerTransport};
pub use snapshot::{
    BackupStatus, Balance, Coin, Reuse, Signer, SignerBadge, SignerState, SyncState, SyncStatus,
    Transaction, WalletSnapshot,
};

mod actions;
mod addresses;
mod coins;
mod grid;
mod outpoint;
mod payment_code;
mod receive;
mod redacted;
pub mod send;
mod shell;
mod signers;
mod transactions;
mod window;
mod workspace;

pub use window::{
    confirm_payment, mark_paid, replace_snapshot, wallet, MIN_SIZE, TITLE, WINDOW_SIZE,
};

mod preferences;
pub use preferences::{Backend, Connection, Factor, Pin, Settings};
