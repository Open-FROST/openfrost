//! This module caches durable-key selection, active and anchor row references and selected
//! accessibility proxy rows per [`super::TableModel::revision`].

use std::collections::{BTreeMap, BTreeSet};

use super::model::{RowRef, TableModel};
use super::selection_range::SelectionRange;
use super::selection_scan::RefPair;
use super::Table;

pub(super) const MAX_SELECTED_PROXIES: usize = 64;
const LINEAR_SCAN_THRESHOLD: usize = 64;
pub(super) type SelectedSets = (BTreeMap<u64, usize>, BTreeSet<usize>);

#[derive(Default)]
pub(super) struct SelectionState {
    reconciled_rev: u64,
    selected: BTreeMap<u64, usize>,
    selected_rows: BTreeSet<usize>,
    selected_proxies: Vec<usize>,
    pub(super) active: Option<RowRef>,
    pub(super) anchor: Option<RowRef>,
    pub(super) range: Option<SelectionRange>,
}

impl SelectionState {
    pub(super) fn new(model: &dyn TableModel) -> SelectionState {
        let active = (model.rows() > 0).then(|| RowRef {
            row: 0,
            key: model.row_key(0),
        });
        SelectionState {
            reconciled_rev: model.revision(),
            active,
            ..SelectionState::default()
        }
    }

    pub(super) fn clear_selected(&mut self) {
        self.selected.clear();
        self.selected_rows.clear();
        self.range = None;
    }

    fn clear_all(&mut self) {
        self.clear_selected();
        self.selected_proxies.clear();
        self.active = None;
        self.anchor = None;
    }

    pub(super) fn selected_len(&self) -> usize {
        self.selected_rows.len()
    }

    pub(super) fn refresh_proxies(&mut self) {
        self.selected_proxies.clear();
        let rows = self.selected_rows.iter().take(MAX_SELECTED_PROXIES);
        self.selected_proxies.extend(rows.copied());
    }

    pub(super) fn insert_row(&mut self, key: u64, row: usize) {
        let _ = self.insert_row_unique(key, row);
    }

    pub(super) fn insert_row_unique(&mut self, key: u64, row: usize) -> bool {
        let mut unique = true;
        if let Some(old_row) = self.selected.insert(key, row) {
            if old_row != row {
                self.selected_rows.remove(&old_row);
                unique = false;
            }
        }
        self.selected_rows.insert(row);
        unique
    }

    pub(super) fn insert_if_vacant(&mut self, key: u64, row: usize) {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.selected.entry(key) {
            slot.insert(row);
            self.selected_rows.insert(row);
        }
    }

    pub(super) fn remove_row(&mut self, key: u64, row: usize) {
        if self.selected.get(&key) == Some(&row) {
            self.selected.remove(&key);
        }
        self.selected_rows.remove(&row);
    }
}

impl Table {
    /// `selected` returns the currently selected zero-based row indices in ascending order.
    ///
    /// When the model revision is unchanged, this call takes O(selected) time with no model
    /// lookups. When the revision changed, it first reconciles once using up to 66
    /// [`TableModel::row_for_key`] calls, or one scan of the model above 64 selected keys.
    pub fn selected(&self) -> Vec<usize> {
        let _ = self.reconcile_model();
        let rows = &self.selection.borrow().selected_rows;
        rows.iter().copied().collect()
    }

    /// `selected_keys` returns the live durable row keys currently selected in the model.
    ///
    /// When the model revision is unchanged, this call takes O(selected) time with no model
    /// lookups. When the revision changed, it first reconciles once using up to 66
    /// [`TableModel::row_for_key`] calls, or one scan of the model above 64 selected keys.
    pub fn selected_keys(&self) -> Vec<u64> {
        let _ = self.reconcile_model();
        self.selection.borrow().selected.keys().copied().collect()
    }

    /// Return the sole selected key without copying a multi-selection.
    pub fn single_selected_key(&self) -> Option<u64> {
        self.reconcile_model();
        let state = self.selection.borrow();
        let keys = &state.selected;
        keys.keys().next().copied().filter(|_| keys.len() == 1)
    }

    pub(super) fn reconcile_model(&self) -> bool {
        let rev = self.model.revision();
        if self.selection.borrow().reconciled_rev == rev {
            return false;
        }
        if self.rev_active_in_view.get().is_none() {
            let active = self.selection.borrow().active;
            let in_view = active.is_some_and(|rr| self.is_row_pos_in_view(rr.row));
            self.rev_active_in_view.set(Some(in_view));
        }
        let mut state = self.selection.borrow_mut();
        state.reconciled_rev = rev;
        state.range = None;
        let total = self.model.rows();
        if total == 0 {
            state.clear_all();
            return true;
        }
        let scanned = self.reconcile_selected_entries(&mut state, total);
        self.reconcile_active_and_anchor(&mut state, total, scanned);
        true
    }

    /// `reconcile_selected_entries` returns the anchor and active rows when it scanned the
    /// model, because that scan already found them.
    fn reconcile_selected_entries(
        &self,
        state: &mut SelectionState,
        total: usize,
    ) -> Option<RefPair> {
        if state.selected.is_empty() {
            state.selected_rows.clear();
            state.selected_proxies.clear();
            return None;
        }
        let mut scanned = None;
        (state.selected, state.selected_rows) = if state.selected.len() <= LINEAR_SCAN_THRESHOLD {
            self.reconcile_selected_indexed(&state.selected, total)
        } else {
            let refs = [state.anchor, state.active];
            let (sets, found) = self.reconcile_selected_scan(&state.selected, refs, total);
            scanned = Some(found);
            sets
        };
        state.refresh_proxies();
        scanned
    }

    fn reconcile_selected_indexed(
        &self,
        prev: &BTreeMap<u64, usize>,
        total: usize,
    ) -> SelectedSets {
        let (mut live_selected, mut live_rows) = (BTreeMap::new(), BTreeSet::new());
        for (&key, &stored) in prev {
            let live = (stored < total && self.model.row_key(stored) == key)
                .then_some(stored)
                .or_else(|| self.model.row_for_key(key).filter(|&r| r < total));
            if let Some(row) = live {
                live_selected.insert(key, row);
                live_rows.insert(row);
            }
        }
        (live_selected, live_rows)
    }

    fn reconcile_active_and_anchor(
        &self,
        state: &mut SelectionState,
        total: usize,
        scanned: Option<RefPair>,
    ) {
        let [anchor, active] = scanned.unwrap_or_else(|| {
            [state.anchor, state.active]
                .map(|rr| rr.and_then(|rr| self.resolve_row_ref(rr, &state.selected, total)))
        });
        state.anchor = anchor;
        // When the active key disappears, keep the active row at the clamped index so the focus
        // mark shows the replacement row before any activation key runs.
        state.active = match state.active {
            Some(prev) => active.or_else(|| self.row_ref_at(prev.row.min(total - 1))),
            None => self.row_ref_at(0),
        };
    }

    fn resolve_row_ref(
        &self,
        rr: RowRef,
        selected: &BTreeMap<u64, usize>,
        total: usize,
    ) -> Option<RowRef> {
        if rr.row < total && self.model.row_key(rr.row) == rr.key {
            return Some(rr);
        }
        let row = selected
            .get(&rr.key)
            .copied()
            .filter(|&r| r < total)
            .or_else(|| self.model.row_for_key(rr.key).filter(|&r| r < total))?;
        Some(RowRef { row, key: rr.key })
    }

    pub(super) fn row_ref_at(&self, row: usize) -> Option<RowRef> {
        let key = (row < self.model.rows()).then(|| self.model.row_key(row))?;
        Some(RowRef { row, key })
    }

    pub(super) fn is_row_selected(&self, row: usize) -> bool {
        self.selection.borrow().selected_rows.contains(&row)
    }

    pub(super) fn selected_proxies(&self) -> Vec<usize> {
        self.selection.borrow().selected_proxies.clone()
    }

    pub(super) fn resolved_active_row(&self) -> Option<usize> {
        let last = self.model.rows().checked_sub(1)?;
        let active = self.selection.borrow().active;
        Some(active.map_or(0, |rr| rr.row.min(last)))
    }

    pub(super) fn set_active_row(&mut self, row: usize) {
        self.selection.borrow_mut().active = self.row_ref_at(row);
        self.rev_active_in_view.set(None);
    }

    pub(super) fn set_active_and_anchor(&mut self, row: usize) {
        let rr = self.row_ref_at(row);
        let mut state = self.selection.borrow_mut();
        state.active = rr;
        state.anchor = rr;
        self.rev_active_in_view.set(None);
    }

    pub(super) fn select_only(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        let mut state = self.selection.borrow_mut();
        state.clear_selected();
        state.insert_row(rr.key, rr.row);
        state.range = Some(SelectionRange::exact((rr.row, rr.row)));
        state.refresh_proxies();
        state.active = Some(rr);
        state.anchor = Some(rr);
        self.rev_active_in_view.set(None);
    }

    pub(super) fn toggle_row_selection(&mut self, row: usize) {
        let Some(rr) = self.row_ref_at(row) else {
            return;
        };
        let mut state = self.selection.borrow_mut();
        // Toggle deselects only this row. A key selected on another row moves here, the same as
        // any other key reuse.
        if state.selected.get(&rr.key) == Some(&rr.row) {
            state.remove_row(rr.key, rr.row);
            if state.anchor.is_some_and(|a| a.key == rr.key) {
                let last = state.selected_rows.iter().next_back().copied();
                state.anchor = last.and_then(|r| self.row_ref_at(r));
            }
        } else {
            state.insert_row(rr.key, rr.row);
            state.anchor = Some(rr);
        }
        state.range = None;
        state.active = Some(rr);
        state.refresh_proxies();
        self.rev_active_in_view.set(None);
    }

    pub(super) fn current_anchor_row(&self, fallback: usize, last: usize) -> usize {
        let state = self.selection.borrow();
        let row = state.anchor.or(state.active).map_or(fallback, |r| r.row);
        row.min(last)
    }
}
