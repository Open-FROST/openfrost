//! This module reconciles more than 64 selected keys, the anchor and the active row in one scan of
//! the model.

use std::collections::{BTreeMap, BTreeSet};

use super::model::RowRef;
use super::selection::SelectedSets;
use super::Table;

/// `RefPair` holds the anchor and the active row references, in that order.
pub(super) type RefPair = [Option<RowRef>; 2];

/// `RefScan` finds the live row of one stored row reference during the scan.
#[derive(Clone, Copy)]
struct RefScan {
    want: Option<RowRef>,
    found: Option<usize>,
}

impl RefScan {
    fn new(want: Option<RowRef>) -> RefScan {
        RefScan { want, found: None }
    }

    fn visit(&mut self, row: usize, key: u64) {
        let Some(want) = self.want.filter(|want| want.key == key) else {
            return;
        };
        // The stored row wins over an earlier duplicate, so a malformed model keeps the record.
        if row == want.row || self.found.is_none() {
            self.found = Some(row);
        }
    }

    fn resolved(self) -> Option<RowRef> {
        Some(RowRef {
            row: self.found?,
            key: self.want?.key,
        })
    }
}

impl Table {
    /// `reconcile_selected_scan` finds every selected key and the `refs` rows in one pass. Each
    /// key keeps its stored row when that row still holds the key, else its first matching row.
    pub(super) fn reconcile_selected_scan(
        &self,
        prev: &BTreeMap<u64, usize>,
        refs: RefPair,
        total: usize,
    ) -> (SelectedSets, RefPair) {
        let (mut live_selected, mut live_rows) = (BTreeMap::new(), BTreeSet::new());
        let mut scans = refs.map(RefScan::new);
        for row in 0..total {
            let key = self.model.row_key(row);
            scans.iter_mut().for_each(|scan| scan.visit(row, key));
            let Some(&stored) = prev.get(&key) else {
                continue;
            };
            if row == stored || !live_selected.contains_key(&key) {
                if let Some(old) = live_selected.insert(key, row) {
                    live_rows.remove(&old);
                }
                live_rows.insert(row);
            }
        }
        ((live_selected, live_rows), scans.map(RefScan::resolved))
    }
}
