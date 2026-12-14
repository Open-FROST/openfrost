//! This module holds [`LiveQueue`], a bounded, coalescing live-speech queue for wallet updates.

#[path = "live_queue_format.rs"]
mod format;

use std::collections::{BTreeSet, VecDeque};

use self::format::{format_folded_signed, format_speech, format_threshold};
use crate::access::Announcement;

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
/// assistive speech or drop blocking warnings, signed updates or threshold milestones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveQueue {
    queue: VecDeque<WalletSpeech>,
    overflow_count: u64,
    dropped_since_drain: u64,
    folded_signed_slots: BTreeSet<u16>,
    latest_signed_progress: Option<(u16, u16)>,
    omitted_threshold: Option<u16>,
    omitted_warnings: u64,
}

impl LiveQueue {
    /// `new` creates an empty live-speech queue.
    pub fn new() -> LiveQueue {
        LiveQueue::default()
    }

    /// `push` enqueues `event`, coalescing repeated per-slot updates, removing superseded waiting
    /// messages when a signer signs, and prioritizing blocking warnings and signing milestones.
    pub fn push(&mut self, event: WalletSpeech) {
        self.queue.retain(|old| !coalesces_with(old, &event));
        if let WalletSpeech::SignerSigned {
            signed, selected, ..
        } = event
        {
            self.latest_signed_progress = Some((signed, selected));
        }
        if matches!(event, WalletSpeech::ThresholdReached { .. }) {
            self.omitted_threshold = None;
        }
        if self.queue.len() >= MAX_QUEUED_SPEECH && !self.evict_for(&event) {
            self.record_incoming_overflow(&event);
            return;
        }
        if let WalletSpeech::SignerSigned { slot, .. } = event {
            let _ = self.folded_signed_slots.remove(&slot);
        }
        self.queue.push_back(event);
    }

    /// `drain_announcements` converts queued events into sanitized [`Announcement`] items and
    /// appends concise summaries when earlier updates or milestones were aggregated.
    pub fn drain_announcements(&mut self) -> Vec<Announcement> {
        let mut out: Vec<Announcement> = self.queue.drain(..).map(format_speech).collect();
        if let Some(threshold) = self.omitted_threshold.take() {
            out.push(format_threshold(threshold));
        }
        let folded = std::mem::take(&mut self.folded_signed_slots).len() as u64;
        let progress = self.latest_signed_progress.take();
        if folded > 0 {
            out.push(format_folded_signed(folded, progress));
        }
        let omitted_warn = std::mem::take(&mut self.omitted_warnings);
        if omitted_warn > 0 {
            let noun = if omitted_warn == 1 {
                "warning"
            } else {
                "warnings"
            };
            let msg = format!("{omitted_warn} additional blocking {noun} omitted.");
            out.push(Announcement::assertive(msg));
        }
        let dropped = std::mem::take(&mut self.dropped_since_drain);
        if dropped > 0 {
            let noun = if dropped == 1 { "update" } else { "updates" };
            let msg = format!("{dropped} earlier status {noun} omitted.");
            out.push(Announcement::polite(msg));
        }
        out
    }

    /// `overflow_count` returns the total number of queued items evicted or folded since creation.
    pub const fn overflow_count(&self) -> u64 {
        self.overflow_count
    }

    fn evict_for(&mut self, incoming: &WalletSpeech) -> bool {
        let rank = speech_rank(incoming);
        if let Some(idx) = self.queue.iter().position(|e| speech_rank(e) == 0) {
            let _ = self.queue.remove(idx);
            self.dropped_since_drain = self.dropped_since_drain.saturating_add(1);
            self.overflow_count = self.overflow_count.saturating_add(1);
            return true;
        }
        if rank > 1 && self.evict_rank(1) {
            return true;
        }
        rank > 2 && self.evict_rank(2)
    }

    fn evict_rank(&mut self, target_rank: u8) -> bool {
        let Some(idx) = self
            .queue
            .iter()
            .position(|e| speech_rank(e) == target_rank)
        else {
            return false;
        };
        let removed = self.queue.remove(idx);
        self.overflow_count = self.overflow_count.saturating_add(1);
        match removed {
            Some(WalletSpeech::SignerSigned { slot, .. }) => {
                let _ = self.folded_signed_slots.insert(slot);
            }
            Some(WalletSpeech::ThresholdReached { threshold }) => {
                self.omitted_threshold = Some(threshold);
            }
            _ => {}
        }
        true
    }

    fn record_incoming_overflow(&mut self, incoming: &WalletSpeech) {
        self.overflow_count = self.overflow_count.saturating_add(1);
        match *incoming {
            WalletSpeech::SignerWaiting { .. } | WalletSpeech::SignerConnection { .. } => {
                self.dropped_since_drain = self.dropped_since_drain.saturating_add(1);
            }
            WalletSpeech::SignerSigned { slot, .. } => {
                let _ = self.folded_signed_slots.insert(slot);
            }
            WalletSpeech::ThresholdReached { threshold } => {
                self.omitted_threshold = Some(threshold);
            }
            WalletSpeech::BlockingWarning { .. } => {
                self.omitted_warnings = self.omitted_warnings.saturating_add(1);
            }
        }
    }
}

fn coalesces_with(old: &WalletSpeech, new: &WalletSpeech) -> bool {
    same_slot_event(old, new) || same_global_event(old, new)
}

fn same_slot_event(old: &WalletSpeech, new: &WalletSpeech) -> bool {
    matches!(
        (old, new),
        (WalletSpeech::SignerWaiting { slot: a, .. }, WalletSpeech::SignerWaiting { slot: b, .. })
            | (WalletSpeech::SignerWaiting { slot: a, .. }, WalletSpeech::SignerSigned { slot: b, .. })
            | (
                WalletSpeech::SignerConnection { slot: a, .. },
                WalletSpeech::SignerConnection { slot: b, .. }
            )
            | (WalletSpeech::SignerSigned { slot: a, .. }, WalletSpeech::SignerSigned { slot: b, .. })
            if a == b
    )
}

fn same_global_event(old: &WalletSpeech, new: &WalletSpeech) -> bool {
    matches!(
        (old, new),
        (
            WalletSpeech::ThresholdReached { .. },
            WalletSpeech::ThresholdReached { .. }
        )
    ) || matches!(
        (old, new),
        (
            WalletSpeech::BlockingWarning { kind: ka, detail: da },
            WalletSpeech::BlockingWarning { kind: kb, detail: db }
        ) if ka == kb && da == db
    )
}

fn speech_rank(event: &WalletSpeech) -> u8 {
    match event {
        WalletSpeech::SignerWaiting { .. } | WalletSpeech::SignerConnection { .. } => 0,
        WalletSpeech::SignerSigned { .. } => 1,
        WalletSpeech::ThresholdReached { .. } => 2,
        WalletSpeech::BlockingWarning { .. } => 3,
    }
}

#[cfg(test)]
#[path = "live_queue_tests.rs"]
mod tests;
