//! Unit tests verifying retained cell string allocation capacity in published snapshots.

use super::MAX_A11Y_CELL_BYTES;
use crate::access::{A11yValue, Role};
use crate::geometry::Size;
use crate::theme::Theme;
use crate::widgets::table::{Align, Column, Table, TableModel};
use crate::App;

struct WideCharModel {
    fill: char,
    count: usize,
}

impl TableModel for WideCharModel {
    fn rows(&self) -> usize {
        3
    }
    fn revision(&self) -> u64 {
        0
    }
    fn row_key(&self, row: usize) -> u64 {
        100 + row as u64
    }
    fn cell(&self, _row: usize, _col: usize) -> String {
        std::iter::repeat_n(self.fill, self.count).collect()
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn single_column() -> Vec<Column> {
    vec![Column {
        title: "Label".into(),
        width: 200.0,
        min_width: 40.0,
        align: Align::Left,
        sortable: false,
    }]
}

fn assert_snapshot_cell_capacities(app: &App, fill: char) {
    let snap = app.snapshot_ref();
    let mut checked = 0usize;
    for node in &snap.nodes {
        if node.role != Role::Cell {
            continue;
        }
        let Some(A11yValue::Text(text)) = &node.value else {
            panic!("expected cell text");
        };
        assert!(text.len() <= MAX_A11Y_CELL_BYTES);
        assert!(
            text.capacity() <= MAX_A11Y_CELL_BYTES,
            "fill {fill:?}: capacity {} exceeded budget {MAX_A11Y_CELL_BYTES}",
            text.capacity()
        );
        assert!(text.ends_with('…'));
        checked += 1;
    }
    assert!(checked >= 1);
}

#[test]
fn published_cell_strings_retain_capacity_within_byte_budget() {
    for (fill, count) in [('😀', MAX_A11Y_CELL_BYTES), ('\x01', 30_000), ('a', 70_000)] {
        let model = WideCharModel { fill, count };
        let table = Table::new(single_column(), Box::new(model));
        let mut app = App::new(Box::new(table), Theme::light());
        // Inspect the first retained snapshot before any resize republishes from cache.
        assert_snapshot_cell_capacities(&app, fill);
        app.resize(Size::new(240.0, 140.0), 1.0);
        assert_snapshot_cell_capacities(&app, fill);
    }
}
