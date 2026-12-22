//! This module formats [`StatusBar`] backend and signer accessible text and values.

use std::collections::BTreeSet;

use crate::access_escape::paint_label;

use super::{BackendStatus, SignerStatusDot, StatusBar, MAX_TEXT_CHARS};
use crate::access::{A11yKey, A11yValue, NodeId};
use crate::widgets::sats::format_grouped_u64;
use crate::widgets::signer_name;

pub(super) fn block_progress(current: u64, target: u64) -> String {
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

impl StatusBar {
    /// `backend_parts` splits the backend summary into the sanitized backend name and the state
    /// that follows it, such as `connected, block 890,000`. The painter keeps the state's first
    /// word beside the name, so the name gives way first when room runs out.
    pub(super) fn backend_parts(&self) -> (String, String) {
        if let Some(notice) = self.notice {
            return (String::new(), paint_label(notice, MAX_TEXT_CHARS));
        }
        let (name, state) = self.format_backend(|s| paint_label(s, MAX_TEXT_CHARS).into());
        (name.into_string(), state.into_string())
    }

    fn format_backend(
        &self,
        render: impl Fn(&str) -> crate::A11yText,
    ) -> (crate::A11yText, crate::A11yText) {
        let backend = |name: &str| render(&folded_backend(name));
        match &self.backend {
            BackendStatus::Connected { name, block_height } => {
                let h = format_grouped_u64(*block_height);
                (backend(name), format!("connected, block {h}").into())
            }
            BackendStatus::Syncing {
                name,
                current_height,
                target_height,
            } => {
                let progress = block_progress(*current_height, *target_height);
                (backend(name), format!("syncing. {progress}").into())
            }
            BackendStatus::Offline { name } => (backend(name), "offline".into()),
            BackendStatus::Failed { name, recovery } => {
                (backend(name), failed_state(render(recovery)))
            }
        }
    }

    /// `backend_summary` returns the full summary text and the accessible value, which carries
    /// the block height while connected or syncing.
    pub(super) fn backend_summary(&self) -> (crate::A11yText, A11yValue) {
        if let Some(notice) = self.notice {
            let text = crate::access_escape::a11y_label(notice, "");
            return (text.clone(), A11yValue::Text(text));
        }
        let (name, state) = self.format_backend(|s| crate::access_escape::a11y_label(s, ""));
        let text = crate::A11yText::join([name, state], " ");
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

pub(super) fn signer_a11y_name(dot: &SignerStatusDot) -> crate::A11yText {
    signer_name(dot.slot, &dot.name)
}

/// Fold before either cap. One extra character lets each renderer detect overflow.
fn folded_backend(raw: &str) -> String {
    let mut space = false;
    let mut folded = String::new();
    let mut count = 0;
    for c in raw.chars() {
        if crate::access_escape::label_space(c) {
            space = !folded.is_empty();
            continue;
        }
        if space {
            folded.push(' ');
            count += 1;
            space = false;
        }
        folded.push(c);
        count += 1;
        if count > MAX_TEXT_CHARS {
            break;
        }
    }
    if folded.is_empty() {
        folded.push_str("Backend");
    }
    folded
}

fn failed_state(r: crate::A11yText) -> crate::A11yText {
    if r.trim().is_empty() {
        "failed".into()
    } else {
        r.surround("failed. ", "")
    }
}
