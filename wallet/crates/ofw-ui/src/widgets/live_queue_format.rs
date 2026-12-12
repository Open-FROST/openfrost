//! This module formats [`super::WalletSpeech`] items into sanitized [`Announcement`] values.

use super::{WalletSpeech, WarningKind};
use crate::access::{sanitize_live_arg, Announcement};

pub(super) fn format_speech(event: WalletSpeech) -> Announcement {
    match event {
        WalletSpeech::SignerWaiting { slot, nickname } => {
            let who = signer_prefix(slot, &nickname);
            Announcement::polite(format!("{who} is waiting for a response."))
        }
        WalletSpeech::SignerConnection {
            slot,
            nickname,
            online,
        } => {
            let who = signer_prefix(slot, &nickname);
            let state = if online { "connected" } else { "offline" };
            Announcement::polite(format!("{who} is {state}."))
        }
        WalletSpeech::SignerSigned {
            slot,
            nickname,
            signed,
            selected,
            threshold,
        } => format_signed(slot, &nickname, signed, selected, threshold),
        WalletSpeech::ThresholdReached { threshold } => format_threshold(threshold),
        WalletSpeech::BlockingWarning { kind, detail } => format_warning(kind, &detail),
    }
}

pub(super) fn format_threshold(threshold: u16) -> Announcement {
    Announcement::polite(format!(
        "The selected {threshold}-signer threshold has enough signature responses. Review the transaction on each signer before broadcast."
    ))
}

pub(super) fn format_folded_signed(count: u64, progress: Option<(u16, u16)>) -> Announcement {
    let noun = if count == 1 { "signer" } else { "signers" };
    let msg = match progress {
        Some((signed, selected)) => format!(
            "{count} additional {noun} returned signature responses ({signed} of {selected} selected)."
        ),
        None => format!("{count} additional {noun} returned signature responses."),
    };
    Announcement::polite(msg)
}

fn signer_prefix(slot: u16, nickname: &str) -> String {
    let safe = sanitize_live_arg(nickname);
    if safe.trim().is_empty() {
        format!("Signer {slot}")
    } else {
        format!("Signer {slot}, {safe},")
    }
}

fn format_signed(
    slot: u16,
    nick: &str,
    signed: u16,
    selected: u16,
    threshold: u16,
) -> Announcement {
    let who = signer_prefix(slot, nick);
    let tail = match threshold.saturating_sub(signed) {
        0 => "No more responses are required.".to_string(),
        1 => "1 more response is required.".to_string(),
        n => format!("{n} more responses are required."),
    };
    Announcement::polite(format!(
        "{who} is now Signed. {signed} of {selected} selected signers have returned signature responses. {tail}"
    ))
}

fn format_warning(kind: WarningKind, detail: &str) -> Announcement {
    let prefix = match kind {
        WarningKind::WrongNetwork => "Wrong network warning.",
        WarningKind::AssuranceStandardPair => "Standard assurance warning.",
        WarningKind::BackendError => "Backend error.",
        WarningKind::ValidationRejected => "Validation rejected.",
    };
    let safe = sanitize_live_arg(detail);
    if safe.trim().is_empty() {
        Announcement::assertive(prefix)
    } else {
        Announcement::assertive(format!("{prefix} {safe}"))
    }
}
