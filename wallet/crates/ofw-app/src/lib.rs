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
enum InputError {
    TooLong,
    PrivateKey,
}

fn check_input(text: &str) -> Result<(), InputError> {
    check_length(text)?;
    ofw_wallet::screen_input(text).map_err(|_| InputError::PrivateKey)
}

fn check_length(text: &str) -> Result<(), InputError> {
    // Bound the scan by the largest field including its overflow sentinel.
    const MAX_BYTES: usize = (preferences::MAX_INPUT + 1) * char::MAX.len_utf8();
    if text.len() > MAX_BYTES {
        return Err(InputError::TooLong);
    }
    Ok(())
}

fn screen(text: &str) -> Result<(), &'static str> {
    check_length(text).map_err(|_| "Text too long.")?;
    ofw_wallet::screen_plain_input(text).map_err(|_| REFUSED)
}

fn text_field() -> ofw_ui::TextField {
    ofw_ui::TextField::new()
        .with_validator(screen)
        .with_decoders(ofw_wallet::INPUT_DECODERS)
}
