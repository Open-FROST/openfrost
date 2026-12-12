//! This module holds [`LiveQueue`], a bounded, coalescing live-speech queue for wallet updates.

use std::collections::VecDeque;

use crate::access::{sanitize_live_arg, Announcement};

/// This constant caps the number of queued speech entries retained between frame drains.
pub const MAX_QUEUED_SPEECH: usize = 16;

/// `WarningKind` classifies high-priority blocking alerts spoken with assertive urgency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// A transaction, address or signer targets another Bitcoin network.
    WrongNetwork,
    /// Two or more Standard-assurance signers are selected together.
    AssuranceStandardPair,
    /// The configured Bitcoin backend failed and needs attention.
    BackendError,
    /// Input or transaction validation rejected an action.
    ValidationRejected,
}

/// `WalletSpeech` names the fixed speech templates that wallet chrome may enqueue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletSpeech {
    /// A signer is waiting for a transport response.
    SignerWaiting {
        /// This number identifies the signer slot.
        slot: u16,
        /// This label gives the signer's nickname before sanitization.
        nickname: String,
    },
    /// A signer came online or went offline.
    SignerConnection {
        /// This number identifies the signer slot.
        slot: u16,
        /// This label gives the signer's nickname before sanitization.
        nickname: String,
        /// This flag is true when the signer is connected.
        online: bool,
    },
    /// A signer returned a signature response.
    SignerSigned {
        /// This number identifies the signer slot.
        slot: u16,
        /// This label gives the signer's nickname before sanitization.
        nickname: String,
        /// This count gives how many selected signers returned responses.
        signed: u16,
        /// This count gives how many signers are selected for signing.
        selected: u16,
        /// This count gives the wallet threshold required before broadcast.
        threshold: u16,
    },
    /// Enough signature responses arrived to meet the wallet threshold.
    ThresholdReached {
        /// This count gives the met signing threshold.
        threshold: u16,
    },
    /// A blocking security or validation warning requires immediate notice.
    BlockingWarning {
        /// This kind chooses the fixed assertive announcement prefix.
        kind: WarningKind,
        /// This short detail describes the condition before sanitization.
        detail: String,
    },
}

/// `LiveQueue` bounds and coalesces spoken wallet updates so repeated transport events never flood
/// assistive speech or drop signed and threshold milestones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveQueue {
    queue: VecDeque<WalletSpeech>,
    overflow_count: u64,
    dropped_since_drain: u64,
}

impl LiveQueue {
    /// `new` creates an empty live-speech queue.
    pub fn new() -> LiveQueue {
        LiveQueue::default()
    }

    /// `push` enqueues `event`, coalescing repeated waiting or connection updates per slot and
    /// preserving signed and threshold milestones when the queue overflows.
    pub fn push(&mut self, event: WalletSpeech) {
        self.queue.retain(|old| !coalesces_with(old, &event));
        if self.queue.len() >= MAX_QUEUED_SPEECH && !self.evict_for(&event) {
            self.record_drop();
            return;
        }
        self.queue.push_back(event);
    }

    /// `drain_announcements` converts queued events into sanitized [`Announcement`] items and
    /// appends a summary when earlier updates were omitted.
    pub fn drain_announcements(&mut self) -> Vec<Announcement> {
        let mut out: Vec<Announcement> = self.queue.drain(..).map(format_speech).collect();
        let dropped = std::mem::take(&mut self.dropped_since_drain);
        if dropped > 0 {
            let noun = if dropped == 1 { "update" } else { "updates" };
            let msg = format!("{dropped} earlier status {noun} omitted.");
            out.push(Announcement::polite(msg));
        }
        out
    }

    /// `overflow_count` returns the total number of status updates dropped since construction.
    pub const fn overflow_count(&self) -> u64 {
        self.overflow_count
    }

    fn evict_for(&mut self, incoming: &WalletSpeech) -> bool {
        let max_tier = speech_rank(incoming).min(2);
        let idx =
            (0..=max_tier).find_map(|tier| self.queue.iter().position(|e| speech_rank(e) == tier));
        let Some(idx) = idx else {
            return false;
        };
        let _ = self.queue.remove(idx);
        self.record_drop();
        true
    }

    fn record_drop(&mut self) {
        self.overflow_count = self.overflow_count.saturating_add(1);
        self.dropped_since_drain = self.dropped_since_drain.saturating_add(1);
    }
}

fn coalesces_with(old: &WalletSpeech, new: &WalletSpeech) -> bool {
    matches!(
        (old, new),
        (WalletSpeech::SignerWaiting { slot: a, .. }, WalletSpeech::SignerWaiting { slot: b, .. })
        | (
            WalletSpeech::SignerConnection { slot: a, .. },
            WalletSpeech::SignerConnection { slot: b, .. }
        ) if a == b
    ) || matches!(
        (old, new),
        (
            WalletSpeech::ThresholdReached { .. },
            WalletSpeech::ThresholdReached { .. }
        )
    )
}

fn speech_rank(event: &WalletSpeech) -> u8 {
    match event {
        WalletSpeech::SignerWaiting { .. } | WalletSpeech::SignerConnection { .. } => 0,
        WalletSpeech::BlockingWarning { .. } => 1,
        WalletSpeech::SignerSigned { .. } => 2,
        WalletSpeech::ThresholdReached { .. } => 3,
    }
}

fn signer_prefix(slot: u16, nickname: &str) -> String {
    let safe = sanitize_live_arg(nickname);
    if safe.trim().is_empty() {
        format!("Signer {slot}")
    } else {
        format!("Signer {slot}, {safe},")
    }
}

fn format_speech(event: WalletSpeech) -> Announcement {
    match event {
        WalletSpeech::SignerWaiting { slot, nickname } => {
            let who = signer_prefix(slot, &nickname);
            Announcement::polite(format!("{who} is waiting for a response."))
        }
        WalletSpeech::SignerConnection { slot, nickname, online } => {
            let who = signer_prefix(slot, &nickname);
            let state = if online { "connected" } else { "offline" };
            Announcement::polite(format!("{who} is {state}."))
        }
        WalletSpeech::SignerSigned { slot, nickname, signed, selected, threshold } => {
            format_signed(slot, &nickname, signed, selected, threshold)
        }
        WalletSpeech::ThresholdReached { threshold } => Announcement::polite(format!(
            "The selected {threshold}-signer threshold has enough signature responses. Review the transaction on each signer before broadcast."
        )),
        WalletSpeech::BlockingWarning { kind, detail } => format_warning(kind, &detail),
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

#[cfg(test)]
#[path = "live_queue_tests.rs"]
mod tests;
