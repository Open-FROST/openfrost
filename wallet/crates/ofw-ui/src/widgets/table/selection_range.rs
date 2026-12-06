//! This module updates Shift-extended table selections incrementally by diffing the old and new
//! range ends instead of rebuilding the full range on every event.

use super::selection::SelectionState;
use super::Table;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SelectionRange {
    pub(super) lo: usize,
    pub(super) hi: usize,
    pub(super) exact: bool,
}

impl SelectionRange {
    pub(super) fn exact(bounds: (usize, usize)) -> SelectionRange {
        SelectionRange::new(bounds, true)
    }

    /// `new` records a range that the selection holds. An `exact` range holds every selected row.
    pub(super) fn new(bounds: (usize, usize), exact: bool) -> SelectionRange {
        SelectionRange {
            lo: bounds.0,
            hi: bounds.1,
            exact,
        }
    }
}

impl Table {
    /// `extend_selection_to` selects the range from the anchor to `row`, adding it to the current
    /// selection when `additive` is set.
    ///
    /// While the stored range matches the selection exactly, a Shift move adds or removes only
    /// the rows between the old and new range ends. A new model revision clears the stored range,
    /// so the first Shift move after a revision change rebuilds the range once.
    pub(super) fn extend_selection_to(&mut self, row: usize, additive: bool) {
        let total = self.model.rows();
        if total == 0 {
            return;
        }
        let last = total - 1;
        let target = row.min(last);
        let anchor_row = self.current_anchor_row(target, last);
        let (anchor_ref, active_ref) = (self.row_ref_at(anchor_row), self.row_ref_at(target));
        let new_range = (anchor_row.min(target), anchor_row.max(target));
        let mut state = self.selection.borrow_mut();
        if additive {
            self.extend_additive(&mut state, new_range);
        } else {
            self.extend_non_additive(&mut state, new_range);
        }
        state.anchor = anchor_ref;
        state.active = active_ref;
        state.refresh_proxies();
        self.rev_active_in_view.set(None);
    }

    fn extend_non_additive(&self, state: &mut SelectionState, new_range: (usize, usize)) {
        let new_len = closed_len(new_range);
        let unique = match state.range.filter(|r| r.exact) {
            Some(prev) => self.diff_or_rebuild(state, (prev.lo, prev.hi), new_range, new_len),
            None => {
                state.clear_selected();
                self.insert_closed_range(state, new_range)
            }
        };
        let exact = unique && state.selected_len() == new_len;
        state.range = exact.then_some(SelectionRange::exact(new_range));
    }

    fn extend_additive(&self, state: &mut SelectionState, new_range: (usize, usize)) {
        let mut unique = true;
        match state.range {
            Some(prev) => {
                for range in subtract_closed(new_range, (prev.lo, prev.hi))
                    .into_iter()
                    .flatten()
                {
                    unique &= self.insert_closed_range(state, range);
                }
            }
            None => unique = self.insert_closed_range(state, new_range),
        }
        // The selection holds the whole range, so equal lengths mean it holds nothing else.
        let exact = unique && state.selected_len() == closed_len(new_range);
        state.range = unique.then_some(SelectionRange::new(new_range, exact));
    }

    fn diff_or_rebuild(
        &self,
        state: &mut SelectionState,
        old_range: (usize, usize),
        new_range: (usize, usize),
        new_len: usize,
    ) -> bool {
        let to_remove = subtract_closed(old_range, new_range);
        let to_add = subtract_closed(new_range, old_range);
        let rem_cost: usize = to_remove.iter().flatten().map(|&r| closed_len(r)).sum();
        let add_cost: usize = to_add.iter().flatten().map(|&r| closed_len(r)).sum();
        if rem_cost.saturating_add(add_cost) > new_len {
            state.clear_selected();
            return self.insert_closed_range(state, new_range);
        }
        for range in to_remove.into_iter().flatten() {
            self.remove_closed_range(state, range);
        }
        let mut unique = true;
        for range in to_add.into_iter().flatten() {
            unique &= self.insert_closed_range(state, range);
        }
        unique
    }

    fn insert_closed_range(&self, state: &mut SelectionState, range: (usize, usize)) -> bool {
        let mut unique = true;
        for idx in range.0..=range.1 {
            unique &= state.insert_row_unique(self.model.row_key(idx), idx);
        }
        unique
    }

    fn remove_closed_range(&self, state: &mut SelectionState, range: (usize, usize)) {
        for idx in range.0..=range.1 {
            state.remove_row(self.model.row_key(idx), idx);
        }
    }

    pub(super) fn select_all_live(&mut self) -> bool {
        let total = self.model.rows();
        if total == 0 {
            return false;
        }
        let mut state = self.selection.borrow_mut();
        state.clear_selected();
        for row in 0..total {
            state.insert_if_vacant(self.model.row_key(row), row);
        }
        if state.selected_len() == total {
            state.range = Some(SelectionRange::exact((0, total - 1)));
        }
        state.refresh_proxies();
        true
    }
}

fn subtract_closed(a: (usize, usize), b: (usize, usize)) -> [Option<(usize, usize)>; 2] {
    if a.1 < b.0 || b.1 < a.0 {
        return [Some(a), None];
    }
    let left = (a.0 < b.0).then(|| (a.0, b.0 - 1));
    let right = (a.1 > b.1).then(|| (b.1 + 1, a.1));
    [left, right]
}

fn closed_len(range: (usize, usize)) -> usize {
    range.1.saturating_sub(range.0).saturating_add(1)
}
