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
pub(crate) mod whole;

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

/// Only the slot and fixed words go in the trusted prefix. The nickname shares their cap.
fn signer_name(lead: &str, slot: u16, nickname: &str) -> String {
    use crate::access_escape::{a11y_name, MAX_NAME_CHARS};

    let prefix = format!("{lead}Signer {slot}");
    if ofw_font::display_safe(nickname, MAX_NAME_CHARS)
        .trim()
        .is_empty()
    {
        return prefix;
    }
    a11y_name(&format!("{prefix}, "), nickname, MAX_NAME_CHARS)
}

/// `join_bounded_name` appends `suffix` onto `prefix` while capping the completed painted label
/// to `max_chars` Unicode scalars with a trailing ellipsis when truncated.
pub(crate) fn join_bounded_name(prefix: &str, suffix: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let pre_len = prefix.chars().count();
    if pre_len >= max_chars {
        return prefix.chars().take(max_chars).collect();
    }
    let suf_len = suffix.chars().count();
    if pre_len + suf_len <= max_chars {
        return format!("{prefix}{suffix}");
    }
    let keep = max_chars.saturating_sub(pre_len + 1);
    let cut: String = suffix.chars().take(keep).collect();
    format!("{prefix}{cut}\u{2026}")
}
