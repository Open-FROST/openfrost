//! This module keeps the recent labels that a [`LabelStore`] suggests, each with its origin.
//!
//! A wallet gets only suggestions from its own origin and from records without an origin, as in
//! [`LabelStore::label_for`]. One account therefore never suggests another account's label.

use std::collections::BTreeSet;

use crate::bip329::{parse, Bip329Record};

use super::LabelStore;

/// Most suggestions that [`LabelStore::recent_labels`] returns.
const MAX_RECENT_LABELS: usize = 32;

/// Most remembered labels across all origins. The margin keeps one account's suggestions after a
/// few other accounts add labels.
const MAX_RECENT_ENTRIES: usize = 4 * MAX_RECENT_LABELS;

/// This pairs one remembered label with the canonical origin of its record.
pub(super) type RecentEntry = (Option<String>, String);

impl LabelStore {
    /// `recent_labels` returns up to 32 distinct recent labels for the wallet with `origin`,
    /// newest first, for UI autocomplete.
    ///
    /// It returns labels of records with exactly that origin or with no origin. An origin that
    /// fails to parse matches only records without an origin.
    pub fn recent_labels(&self, origin: Option<&str>) -> Vec<&str> {
        let own = origin.and_then(|text| parse::parse_origin(text).ok());
        let mut seen = BTreeSet::new();
        self.recent
            .iter()
            .filter(|(entry_origin, _)| entry_origin.is_none() || *entry_origin == own)
            .map(|(_, label)| label.as_str())
            .filter(|label| seen.insert(*label))
            .take(MAX_RECENT_LABELS)
            .collect()
    }

    /// Puts `newest` in front of the remembered labels and drops older copies of its entries.
    pub(super) fn push_recent(&mut self, mut newest: Vec<RecentEntry>) {
        let older = std::mem::take(&mut self.recent);
        let kept: Vec<RecentEntry> = {
            let fresh: BTreeSet<&RecentEntry> = newest.iter().collect();
            older
                .into_iter()
                .filter(|entry| !fresh.contains(entry))
                .collect()
        };
        newest.extend(kept);
        newest.truncate(MAX_RECENT_ENTRIES);
        self.recent = newest;
    }
}

/// Returns the newest distinct non-blank labels of `records` with their origins, newest first.
///
/// Only the newest entries can stay in the list, so one batch costs one bounded pass.
pub(super) fn newest_labels(records: &[Bip329Record]) -> Vec<RecentEntry> {
    let mut seen = BTreeSet::new();
    let mut newest = Vec::new();
    for rec in records.iter().rev() {
        if newest.len() == MAX_RECENT_ENTRIES {
            break;
        }
        let Some(label) = rec.label.as_deref().filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        if seen.insert((rec.origin.as_deref(), label)) {
            newest.push((rec.origin.clone(), label.to_owned()));
        }
    }
    newest
}
