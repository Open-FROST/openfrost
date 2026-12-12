//! This module formats [`StatusBar`] backend and signer accessible text and values.

use std::collections::BTreeMap;

use ofw_font::display_safe;

use super::{BackendStatus, SignerStatusDot, StatusBar, MAX_TEXT_CHARS};
use crate::access::{A11yKey, A11yValue, NodeId};
use crate::widgets::join_bounded_name;
use crate::widgets::sats::format_grouped_u64;

impl StatusBar {
    pub(super) fn backend_summary(&self) -> (String, A11yValue) {
        match &self.backend {
            BackendStatus::Connected { name, block_height } => {
                connected_summary(name, *block_height)
            }
            BackendStatus::Syncing {
                name,
                current_height,
                target_height,
            } => syncing_summary(name, *current_height, *target_height),
            BackendStatus::Offline { name } => {
                let text = format!("{} offline", safe_or(name, "Backend"));
                (text.clone(), A11yValue::Text(text))
            }
            BackendStatus::Failed { name, recovery } => failed_summary(name, recovery),
        }
    }
}

pub(super) fn signer_slot_key(
    bar_id: NodeId,
    slot: u16,
    seen: &mut BTreeMap<u16, usize>,
) -> A11yKey {
    let dup = seen.entry(slot).or_insert(0);
    let part = if *dup == 0 {
        format!("slot-{slot}")
    } else {
        format!("slot-{slot}-dup-{}", *dup)
    };
    *dup += 1;
    A11yKey::model("ofw-ui:status-signer", bar_id.raw()).part(part)
}

pub(super) fn signer_a11y_name(dot: &SignerStatusDot) -> String {
    let safe = display_safe(&dot.name, MAX_TEXT_CHARS);
    if safe.trim().is_empty() {
        format!("Signer {}", dot.slot)
    } else {
        join_bounded_name(&format!("Signer {}, ", dot.slot), &safe, MAX_TEXT_CHARS)
    }
}

fn safe_or(raw: &str, fallback: &str) -> String {
    let safe = display_safe(raw, MAX_TEXT_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

fn connected_summary(name: &str, height: u64) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let h = format_grouped_u64(height);
    let text = format!("{s} connected, block {h}");
    let val = match i64::try_from(height) {
        Ok(v) => A11yValue::int(v, text.clone()),
        Err(_) => A11yValue::Text(text.clone()),
    };
    (text, val)
}

fn syncing_summary(name: &str, cur: u64, target: u64) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let (c, t) = (format_grouped_u64(cur), format_grouped_u64(target));
    let text = format!("{s} syncing {c} of {t}");
    let val = match i64::try_from(cur) {
        Ok(v) => A11yValue::int(v, text.clone()),
        Err(_) => A11yValue::Text(text.clone()),
    };
    (text, val)
}

fn failed_summary(name: &str, recovery: &str) -> (String, A11yValue) {
    let s = safe_or(name, "Backend");
    let r = display_safe(recovery, MAX_TEXT_CHARS);
    let text = if r.trim().is_empty() {
        format!("{s} failed")
    } else {
        format!("{s} failed. {r}")
    };
    (text.clone(), A11yValue::Text(text))
}
