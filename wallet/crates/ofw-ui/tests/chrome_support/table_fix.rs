//! Small two-column `TableModel` fixture for `tests/dialog.rs`.

use ofw_ui::widgets::table::{Align, Column as TableCol, TableModel};

pub fn two_cols() -> Vec<TableCol> {
    vec![
        TableCol {
            title: "Date".into(),
            width: 120.0,
            min_width: 40.0,
            align: Align::Left,
            sortable: true,
        },
        TableCol {
            title: "Amount".into(),
            width: 140.0,
            min_width: 40.0,
            align: Align::Right,
            sortable: true,
        },
    ]
}

pub struct SmallModel;

impl TableModel for SmallModel {
    fn rows(&self) -> usize {
        2
    }
    fn revision(&self) -> u64 {
        1
    }
    fn row_key(&self, row: usize) -> u64 {
        row as u64 + 1
    }
    fn cell(&self, row: usize, col: usize) -> String {
        format!("r{row}c{col}")
    }
    fn sort(&mut self, _: usize, _: bool) {}
}
