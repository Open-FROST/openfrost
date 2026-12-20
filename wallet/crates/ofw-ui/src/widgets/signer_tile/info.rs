//! This module defines signer metadata types, state wording and the Decision 31 multi-Standard
//! assurance warning helper.

use std::collections::BTreeSet;

use ofw_font::display_safe;

use crate::access_escape::a11y_label;
use crate::widgets::{join_bounded_name, signer_name, Button};

const ERROR_FALLBACK: &str = "Signer reported an error.";

pub(super) const MAX_TEXT_CHARS: usize = 160;
const SIGNED_DESCRIPTION: &str = "OpenFROST Wallet received a signature response. Compare every output, the network and the fee with the signer screen.";
const STANDARD_PAIR_WARNING: &str = "Two or more selected signers have Standard assurance and lack a separate security chip. OpenFROST recommends Strong signers with at most one Standard device.";

/// `Assurance` records whether a signer isolates keys in a separate security chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assurance {
    /// Keys live in a separate hardware security module such as StrongBox or a TPM.
    Strong,
    /// Keys rely on a general trusted execution environment without a separate security chip.
    Standard,
}

impl Assurance {
    /// `label` returns the accessible text describing this assurance level.
    pub const fn label(self) -> &'static str {
        match self {
            Assurance::Strong => "Strong assurance",
            Assurance::Standard => "Standard assurance",
        }
    }
}

/// `SignerTransport` names the active transport channel for one signer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerTransport {
    /// The signer connects over USB.
    Usb,
    /// The signer exchanges PSBTs over QR codes or files.
    Qr,
    /// The signer communicates over Nostr relays.
    Nostr,
}

impl SignerTransport {
    /// `label` returns the display name of this transport.
    pub const fn label(self) -> &'static str {
        match self {
            SignerTransport::Usb => "USB",
            SignerTransport::Qr => "QR",
            SignerTransport::Nostr => "Nostr",
        }
    }
}

/// `SignerTileState` describes a signer's live operational state on its tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignerTileState {
    /// The signer is connected and ready.
    Ready,
    /// The user should plug in the USB signer.
    PlugIn,
    /// The user can open the QR export view for this signer.
    ShowQr,
    /// A request was sent over Nostr `age_secs` seconds ago.
    AskedOverNostr {
        /// This count gives elapsed seconds since the request went out.
        age_secs: u64,
    },
    /// The wallet is waiting for a signer response.
    Waiting,
    /// The wallet received a signature response from this signer.
    Signed,
    /// The signer is currently offline.
    Offline,
    /// The signer reported an error with a specific recovery instruction.
    Error {
        /// This text describes how the user can recover from the error.
        recovery: String,
    },
}

/// `SignerInfo` holds the immutable identity and live status displayed by a [`super::SignerTile`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignerInfo {
    /// This number identifies the stable signer slot.
    pub slot: u16,
    /// This text gives the user-assigned signer nickname.
    pub nickname: String,
    /// This text gives the hardware manufacturer name.
    pub manufacturer: String,
    /// This text gives the short device identifier shown for verification.
    pub device_id_short: String,
    /// This level distinguishes Strong and Standard hardware assurance.
    pub assurance: Assurance,
    /// This channel names how the wallet reaches the signer.
    pub transport: SignerTransport,
    /// This state controls the visible icon, status text and QR action button.
    pub state: SignerTileState,
    /// This flag reports whether the signer is currently selected for signing or keygen.
    pub selected: bool,
}

/// `standard_assurance_warning` returns the Decision 31 warning when two or more distinct selected
/// signer slots have [`Assurance::Standard`].
pub fn standard_assurance_warning(signers: &[SignerInfo]) -> Option<String> {
    let slots: BTreeSet<u16> = signers
        .iter()
        .filter(|s| s.selected && s.assurance == Assurance::Standard)
        .map(|s| s.slot)
        .collect();
    (slots.len() >= 2).then(|| STANDARD_PAIR_WARNING.to_string())
}

/// `tile_group_name` gives the painted title, with `◊` for each character paint can't show.
pub(super) fn tile_group_name(info: &SignerInfo) -> String {
    let nick = display_safe(&info.nickname, MAX_TEXT_CHARS);
    if nick.trim().is_empty() {
        format!("Signer {}", info.slot)
    } else {
        join_bounded_name(&format!("Signer {}, ", info.slot), &nick, MAX_TEXT_CHARS)
    }
}

/// `tile_a11y_name` names the tile for accessibility. Each character the title paints as `◊`
/// gets its own token there, so a listener can tell the characters apart.
pub(super) fn tile_a11y_name(info: &SignerInfo) -> String {
    signer_name("", info.slot, &info.nickname)
}

pub(super) fn check_box_label(info: &SignerInfo) -> String {
    signer_name("Select ", info.slot, &info.nickname)
}

pub(super) fn qr_button(info: &SignerInfo) -> Button {
    let lead = "Show QR for ";
    let label = join_bounded_name(lead, &tile_group_name(info), MAX_TEXT_CHARS);
    Button::new(label).with_accessible_name(signer_name(lead, info.slot, &info.nickname))
}

pub(super) fn device_summary(info: &SignerInfo) -> String {
    device_fields(info, |raw| display_safe(raw, MAX_TEXT_CHARS))
}

fn device_fields(info: &SignerInfo, render: impl Fn(&str) -> String) -> String {
    [&info.manufacturer, &info.device_id_short]
        .into_iter()
        .map(|s| render(s))
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn meta_summary(info: &SignerInfo) -> String {
    let dev = device_fields(info, |raw| a11y_label(raw, ""));
    if dev.is_empty() {
        info.assurance.label().to_string()
    } else {
        format!("{dev}, {}", info.assurance.label())
    }
}

pub(super) fn status_summary(info: &SignerInfo) -> String {
    format!(
        "{}, {}",
        info.transport.label(),
        state_value_text(&info.state)
    )
}

pub(super) fn visible_status_text(info: &SignerInfo) -> String {
    match &info.state {
        SignerTileState::Error { recovery } => {
            let safe = display_safe(recovery, MAX_TEXT_CHARS);
            format!(
                "{} · Error. {}",
                info.transport.label(),
                if safe.trim().is_empty() {
                    ERROR_FALLBACK
                } else {
                    &safe
                }
            )
        }
        _ => format!(
            "{} · {}",
            info.transport.label(),
            state_value_text(&info.state)
        ),
    }
}

pub(super) fn state_value_text(state: &SignerTileState) -> String {
    match state {
        SignerTileState::Ready => "Ready".to_string(),
        SignerTileState::PlugIn => "Plug in".to_string(),
        SignerTileState::ShowQr => "Show QR".to_string(),
        SignerTileState::AskedOverNostr { age_secs } => {
            format!("Asked over Nostr, {} ago", format_age(*age_secs))
        }
        SignerTileState::Waiting => "Waiting".to_string(),
        SignerTileState::Signed => "Signed".to_string(),
        SignerTileState::Offline => "Offline".to_string(),
        SignerTileState::Error { .. } => "Error".to_string(),
    }
}

pub(super) fn state_description(state: &SignerTileState) -> String {
    match state {
        SignerTileState::Ready => "Ready to participate in signing.".to_string(),
        SignerTileState::PlugIn => "Connect this signer over USB to continue.".to_string(),
        SignerTileState::ShowQr => {
            "Open the QR view or use file and clipboard transfer.".to_string()
        }
        SignerTileState::AskedOverNostr { .. } => {
            "Waiting for a response from the configured Nostr relay.".to_string()
        }
        SignerTileState::Waiting => "Waiting for the signer to respond.".to_string(),
        SignerTileState::Signed => SIGNED_DESCRIPTION.to_string(),
        SignerTileState::Offline => "This signer is offline.".to_string(),
        SignerTileState::Error { recovery } => a11y_label(recovery, ERROR_FALLBACK),
    }
}

fn format_age(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3_600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3_600)
    }
}
