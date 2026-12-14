//! This module formats [`StatusBar`] backend and signer accessible text and values.

use std::collections::BTreeSet;

use ofw_font::display_safe;

use super::{BackendStatus, SignerStatusDot, StatusBar, MAX_TEXT_CHARS};
use crate::access::{A11yKey, A11yValue, NodeId};
use crate::widgets::join_bounded_name;
use crate::widgets::sats::format_grouped_u64;

impl StatusBar {
    /// `backend_parts` splits the backend summary into the sanitized backend name and the state
    /// that follows it, such as `connected, block 890,000`. The painter keeps the state's first
    /// word beside the name, so the name gives way first when room runs out.
    pub(super) fn backend_parts(&self) -> (String, String) {
        match &self.backend {
            BackendStatus::Connected { name, block_height } => {
                let h = format_grouped_u64(*block_height);
                (safe_or(name, "Backend"), format!("connected, block {h}"))
            }
            BackendStatus::Syncing {
                name,
                current_height,
                target_height,
            } => {
                let (c, t) = (
                    format_grouped_u64(*current_height),
                    format_grouped_u64(*target_height),
                );
                (safe_or(name, "Backend"), format!("syncing {c} of {t}"))
            }
            BackendStatus::Offline { name } => (safe_or(name, "Backend"), "offline".into()),
            BackendStatus::Failed { name, recovery } => {
                (safe_or(name, "Backend"), failed_state(recovery))
            }
        }
    }

    /// `backend_summary` returns the full summary text and the accessible value, which carries
    /// the block height while connected or syncing.
    pub(super) fn backend_summary(&self) -> (String, A11yValue) {
        let (name, state) = self.backend_parts();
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
    let safe = display_safe(&dot.name, MAX_TEXT_CHARS);
    if safe.trim().is_empty() {
        format!("Signer {}", dot.slot)
    } else {
        join_bounded_name(&format!("Signer {}, ", dot.slot), &safe, MAX_TEXT_CHARS)
    }
}

/// `safe_or` sanitizes a backend name and folds each run of whitespace into one space, so the
/// painted name and the spoken name match the measured text.
fn safe_or(raw: &str, fallback: &str) -> String {
    let safe = display_safe(raw, MAX_TEXT_CHARS);
    let folded = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.is_empty() {
        fallback.to_string()
    } else {
        folded
    }
}

fn failed_state(recovery: &str) -> String {
    let r = display_safe(recovery, MAX_TEXT_CHARS);
    if r.trim().is_empty() {
        "failed".to_string()
    } else {
        format!("failed. {r}")
    }
}
