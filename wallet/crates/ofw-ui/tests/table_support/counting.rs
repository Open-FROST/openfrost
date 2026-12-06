//! Call-counting table models for the cost tests in `tests/table_revision.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::App;

use super::{make_app, sample_columns, VIEWPORT};

pub const KEY_OFFSET: u64 = 10_000;

#[derive(Clone)]
pub struct Counters {
    pub rev: Rc<Cell<u64>>,
    pub row_key: Rc<Cell<usize>>,
    pub row_for_key: Rc<Cell<usize>>,
    reversed: Rc<Cell<bool>>,
}

impl Counters {
    pub fn new() -> Counters {
        Counters {
            rev: Rc::new(Cell::new(1)),
            row_key: Rc::new(Cell::new(0)),
            row_for_key: Rc::new(Cell::new(0)),
            reversed: Rc::new(Cell::new(false)),
        }
    }

    pub fn reset(&self) {
        self.row_key.set(0);
        self.row_for_key.set(0);
    }

    pub fn bump_rev(&self) {
        self.rev.set(self.rev.get().wrapping_add(1));
    }

    /// `reverse` flips the row order and bumps the revision.
    pub fn reverse(&self) {
        self.reversed.set(!self.reversed.get());
        self.bump_rev();
    }

    fn position(&self, row: usize, count: usize) -> usize {
        if self.reversed.get() {
            count - 1 - row
        } else {
            row
        }
    }

    fn key_at(&self, row: usize, count: usize) -> u64 {
        self.row_key.set(self.row_key.get() + 1);
        self.position(row, count) as u64 + KEY_OFFSET
    }
}

/// `CountingModel` counts its calls and finds a key's row through an index.
pub struct CountingModel {
    pub count: usize,
    pub counters: Counters,
}

impl TableModel for CountingModel {
    fn rows(&self) -> usize {
        self.count
    }

    fn revision(&self) -> u64 {
        self.counters.rev.get()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.counters.key_at(row, self.count)
    }

    fn row_for_key(&self, key: u64) -> Option<usize> {
        let calls = &self.counters.row_for_key;
        calls.set(calls.get() + 1);
        let pos = usize::try_from(key.checked_sub(KEY_OFFSET)?).ok()?;
        (pos < self.count).then(|| self.counters.position(pos, self.count))
    }

    fn cell(&self, row: usize, col: usize) -> String {
        format!("{row}:{col}")
    }

    fn sort(&mut self, _col: usize, _ascending: bool) {
        self.counters.bump_rev();
    }
}

/// `ScanModel` counts its calls and keeps the default `row_for_key`, which scans every row.
pub struct ScanModel {
    pub count: usize,
    pub counters: Counters,
}

impl TableModel for ScanModel {
    fn rows(&self) -> usize {
        self.count
    }

    fn revision(&self) -> u64 {
        self.counters.rev.get()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.counters.key_at(row, self.count)
    }

    fn cell(&self, row: usize, col: usize) -> String {
        format!("{row}:{col}")
    }

    fn sort(&mut self, _col: usize, _ascending: bool) {
        self.counters.bump_rev();
    }
}

pub fn counting_app(count: usize) -> (App, Rc<RefCell<Table>>, Counters) {
    let counters = Counters::new();
    let model = CountingModel {
        count,
        counters: counters.clone(),
    };
    let (app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    (app, tbl, counters)
}

pub fn scan_app(count: usize) -> (App, Rc<RefCell<Table>>, Counters) {
    let counters = Counters::new();
    let model = ScanModel {
        count,
        counters: counters.clone(),
    };
    let (app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    (app, tbl, counters)
}
