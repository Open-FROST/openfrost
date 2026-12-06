//! This module manages durable-key selection state and active and anchor row references.

use std::collections::BTreeSet;

use super::model::RowRef;
use super::Table;

const LINEAR_SCAN_THRESHOLD: usize = 64;

impl Table {
    /// `selected` returns the currently selected zero-based row indices in ascending order.
    pub fn selected(&self) -> Vec<usize> {
        if self.selected.is_empty() || self.model.rows() == 0 {
            return Vec::new();
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            let mut rows: Vec<usize> = self
                .selected
                .iter()
                .filter_map(|&key| self.model.row_for_key(key))
                .filter(|&row| row < self.model.rows())
                .collect();
            rows.sort_unstable();
            rows.dedup();
            return rows;
        }
        self.scan_selected_rows().0
    }

    /// `selected_keys` returns the durable row keys currently selected in the model.
    pub fn selected_keys(&self) -> Vec<u64> {
        if self.selected.is_empty() || self.model.rows() == 0 {
            return Vec::new();
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            return self
                .selected
                .iter()
                .copied()
                .filter(|&key| self.model.row_for_key(key).is_some())
                .collect();
        }
        self.scan_selected_rows().1.into_iter().collect()
    }

    pub(super) fn row_ref_at(&self, row: usize) -> Option<RowRef> {
        (row < self.model.rows()).then(|| RowRef {
            row,
            key: self.model.row_key(row),
        })
    }

    pub(super) fn resolve_row_ref(&self, rr: RowRef) -> Option<RowRef> {
        let total = self.model.rows();
        if rr.row < total && self.model.row_key(rr.row) == rr.key {
            return Some(rr);
        }
        self.model
            .row_for_key(rr.key)
            .filter(|&row| row < total)
            .map(|row| RowRef { row, key: rr.key })
    }

    pub(super) fn resolved_active_row(&self) -> Option<usize> {
        let total = self.model.rows();
        if total == 0 {
            return None;
        }
        match self.active {
            Some(prev) => Some(
                self.resolve_row_ref(prev)
                    .map_or_else(|| prev.row.min(total - 1), |rr| rr.row),
            ),
            None => Some(0),
        }
    }

    pub(super) fn sync_row_refs(&mut self) {
        let total = self.model.rows();
        self.anchor = self.anchor.and_then(|rr| self.resolve_row_ref(rr));
        if total == 0 {
            self.active = None;
            return;
        }
        self.active = match self.active {
            Some(prev) => self.resolve_row_ref(prev).or_else(|| {
                let row = prev.row.min(total - 1);
                Some(RowRef {
                    row,
                    key: self.model.row_key(row),
                })
            }),
            None => self.row_ref_at(0),
        };
    }

    pub(super) fn select_only(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        self.selected.clear();
        self.selected.insert(rr.key);
        self.active = Some(rr);
        self.anchor = Some(rr);
    }

    pub(super) fn toggle_row_selection(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        if self.selected.remove(&rr.key) {
            if self.anchor.is_some_and(|a| a.key == rr.key) {
                self.anchor = self.last_selected_row_ref();
            }
        } else {
            self.selected.insert(rr.key);
            self.anchor = Some(rr);
        }
        self.active = Some(rr);
    }

    fn last_selected_row_ref(&self) -> Option<RowRef> {
        let total = self.model.rows();
        self.selected.iter().rev().find_map(|&key| {
            self.model
                .row_for_key(key)
                .filter(|&row| row < total)
                .map(|row| RowRef { row, key })
        })
    }

    pub(super) fn extend_selection_to(&mut self, row: usize, additive: bool) {
        let total = self.model.rows();
        if total == 0 {
            return;
        }
        let last = total - 1;
        let target = row.min(last);
        let anchor_row = self
            .anchor
            .or(self.active)
            .map_or(target, |r| r.row)
            .min(last);
        self.anchor = self.row_ref_at(anchor_row);
        if !additive {
            self.selected.clear();
        }
        for idx in anchor_row.min(target)..=anchor_row.max(target) {
            self.selected.insert(self.model.row_key(idx));
        }
        self.active = self.row_ref_at(target);
    }

    pub(super) fn prune_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        if self.model.rows() == 0 {
            self.selected.clear();
            return;
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            self.selected
                .retain(|&key| self.model.row_for_key(key).is_some());
        } else {
            self.selected = self.scan_selected_rows().1;
        }
    }

    fn scan_selected_rows(&self) -> (Vec<usize>, BTreeSet<u64>) {
        let mut rows = Vec::new();
        let mut live_keys = BTreeSet::new();
        for row in 0..self.model.rows() {
            let key = self.model.row_key(row);
            if self.selected.contains(&key) && live_keys.insert(key) {
                rows.push(row);
            }
        }
        (rows, live_keys)
    }
}
