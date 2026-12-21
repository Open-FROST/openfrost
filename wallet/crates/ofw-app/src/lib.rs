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

const REFUSED: &str = "Private key refused.";
fn screen(text: &str) -> Result<(), &'static str> {
    // Bound the scan by the largest field including its overflow sentinel.
    const MAX_BYTES: usize = (preferences::MAX_INPUT + 1) * 4;
    if text.len() > MAX_BYTES {
        return Err("Text too long.");
    }
    ofw_wallet::screen_input(text).map_err(|_| REFUSED)
}
