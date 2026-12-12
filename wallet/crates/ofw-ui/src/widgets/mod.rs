//! This module holds the built-in interactive widgets of the toolkit.

pub mod button;
pub mod dialog;
pub mod header;
pub mod icons;
pub mod label;
pub mod live_queue;
pub mod menu;
pub mod sats;
pub mod secure_field;
pub mod side_rail;
pub mod signer_tile;
pub mod status_bar;
pub mod table;
pub mod text_field;
pub mod tx_diagram;

pub use button::Button;
pub use dialog::{ColumnWidthDialog, Dialog, DialogKind};
pub use header::{Header, NetworkKind};
pub use label::Label;
pub use live_queue::{LiveQueue, WalletSpeech, WarningKind, MAX_QUEUED_SPEECH};
pub use menu::{Menu, MenuCommandOut, MenuLayer};
pub use sats::{
    checked_sum_sats, format_btc_sats, format_fee_rate_tenths, format_grouped_u64, sats_a11y_value,
    MAX_BTC_SATS, SATS_PER_BTC,
};
pub use secure_field::SecureTextField;
pub use side_rail::{RailItem, SideRail};
pub use signer_tile::{
    standard_assurance_warning, Assurance, SignerInfo, SignerTile, SignerTileState, SignerTransport,
};
pub use status_bar::{BackendStatus, SignerPresence, SignerStatusDot, StatusBar};
pub use text_field::TextField;
pub use tx_diagram::{
    compute_fee, TxDiagram, TxFee, TxInput, TxModel, TxOutput, MAX_A11Y_DETAIL_NODES,
    MAX_VISUAL_FLOW_NODES,
};
