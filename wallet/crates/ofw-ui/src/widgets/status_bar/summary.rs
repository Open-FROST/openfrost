//! This module formats [`StatusBar`] backend and signer accessible text and values.

use std::collections::BTreeSet;

use ofw_font::display_safe;

use super::{BackendStatus, SignerStatusDot, StatusBar, MAX_TEXT_CHARS};
use crate::access::{A11yKey, A11yValue, NodeId};
use crate::widgets::sats::format_grouped_u64;
use crate::widgets::signer_name;

fn block_progress(current: u64, target: u64) -> String {
    let current = format_grouped_u64(current);
    let target = format_grouped_u64(target);
    format!("Block {current} of {target}")
}

impl BackendStatus {
    pub(super) fn progress(&self) -> Option<(u64, u64)> {
        match self {
            Self::Syncing {
                current_height,
                target_height,
                ..
            } => Some((*current_height, *target_height)),
            _ => None,
        }
    }
}

/// The platform effect and the snapshot event drain independently. Compare the latest heights
/// with the last pair each drain saw, so a burst of updates leaves just one announcement.
pub(super) fn progress_change(
    last: &mut Option<(u64, u64)>,
    backend: &BackendStatus,
) -> Option<crate::Announcement> {
    let now = backend.progress();
    if *last == now {
        return None;
    }
    *last = now;
    let (current, target) = now?;
    Some(crate::Announcement::polite(block_progress(current, target)))
}

impl StatusBar {
    /// `backend_parts` splits the backend summary into the sanitized backend name and the state
    /// that follows it, such as `connected, block 890,000`. The painter keeps the state's first
    /// word beside the name, so the name gives way first when room runs out.
    pub(super) fn backend_parts(&self) -> (String, String) {
        self.format_backend(|s| display_safe(s, MAX_TEXT_CHARS))
    }

    fn format_backend(&self, render: impl Fn(&str) -> String) -> (String, String) {
        let backend = |name: &str| safe_or(&render(name), "Backend");
        match &self.backend {
            BackendStatus::Connected { name, block_height } => {
                let h = format_grouped_u64(*block_height);
                (backend(name), format!("connected, block {h}"))
            }
            BackendStatus::Syncing {
                name,
                current_height,
                target_height,
            } => {
                let progress = block_progress(*current_height, *target_height);
                (backend(name), format!("syncing. {progress}"))
            }
            BackendStatus::Offline { name } => (backend(name), "offline".into()),
            BackendStatus::Failed { name, recovery } => {
                (backend(name), failed_state(&render(recovery)))
            }
        }
    }

    /// `backend_summary` returns the full summary text and the accessible value, which carries
    /// the block height while connected or syncing.
    pub(super) fn backend_summary(&self) -> (String, A11yValue) {
        let (name, state) = self.format_backend(|s| crate::access_escape::a11y_label(s, ""));
        let text = format!("{name} {state}");
        let height = match &self.backend {
            BackendStatus::Connected { block_height, .. } => Some(*block_height),
            BackendStatus::Syncing { current_height, .. } => Some(*current_height),
            _ => None,
        };
        let value = match height.and_then(|h| i64::try_from(h).ok()) {
            Some(v) => A11yValue::int(v, text.clone()),
            None => A11yValue::Text(text.clone()),
        };
        (text, value)
    }
}

/// `signer_slot_key` keys a signer's node by its slot alone, because a slot names one signer and
/// its node must survive removal and reorder of the others.
pub(super) fn signer_slot_key(bar_id: NodeId, slot: u16) -> A11yKey {
    A11yKey::model("ofw-ui:status-signer", bar_id.raw()).part(format!("slot-{slot}"))
}

/// `unique_slots` keeps the first entry of each slot. A slot names one signer, so a later entry
/// for a listed slot is a duplicate and drops out.
pub(super) fn unique_slots(signers: Vec<SignerStatusDot>) -> Vec<SignerStatusDot> {
    let mut seen = BTreeSet::new();
    signers
        .into_iter()
        .filter(|d| seen.insert(d.slot))
        .collect()
}

pub(super) fn signer_a11y_name(dot: &SignerStatusDot) -> String {
    signer_name(dot.slot, &dot.name)
}

/// Fold whitespace the same way for the measured and spoken backend name.
fn safe_or(safe: &str, fallback: &str) -> String {
    let folded = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.is_empty() {
        fallback.to_string()
    } else {
        folded
    }
}

fn failed_state(r: &str) -> String {
    if r.trim().is_empty() {
        "failed".to_string()
    } else {
        format!("failed. {r}")
    }
}
