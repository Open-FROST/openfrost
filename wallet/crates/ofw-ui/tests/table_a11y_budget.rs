mod table_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{A11yAction, A11yResult, A11ySnapshot, A11yValue, App, Event, Key, Mods, Point, Role};
use table_support::{
    focus_table_body, key_press, make_app, move_pointer, row_node_at, sample_columns, table_node,
    table_of, SHIFT_MODS, VIEWPORT,
};

const FULL_CAP: usize = 64 * 1024;
const PAINT_CAP: usize = 512;

#[derive(Clone)]
struct BigCellState {
    rev: Rc<Cell<u64>>,
    fill: Rc<Cell<char>>,
    cell_calls: Rc<Cell<usize>>,
}

impl BigCellState {
    fn new() -> BigCellState {
        BigCellState {
            rev: Rc::new(Cell::new(0)),
            fill: Rc::new(Cell::new('a')),
            cell_calls: Rc::new(Cell::new(0)),
        }
    }
}

struct BigCellModel {
    rows: usize,
    state: BigCellState,
}

impl TableModel for BigCellModel {
    fn rows(&self) -> usize {
        self.rows
    }
    fn revision(&self) -> u64 {
        self.state.rev.get()
    }
    fn row_key(&self, row: usize) -> u64 {
        1_000 + row as u64
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        let row = usize::try_from(key.checked_sub(1_000)?).ok()?;
        (row < self.rows).then_some(row)
    }
    fn cell(&self, _row: usize, _col: usize) -> String {
        self.state.cell_calls.set(self.state.cell_calls.get() + 1);
        std::iter::repeat_n(self.state.fill.get(), 70_000).collect()
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn select_65_and_scroll_away(app: &mut App) {
    focus_table_body(app);
    app.handle(key_press(Key::Home, Mods::NONE));
    while table_of(app).selected().len() < 65 {
        let key = if 65 - table_of(app).selected().len() >= 5 {
            Key::PageDown
        } else {
            Key::Down
        };
        app.handle(key_press(key, SHIFT_MODS));
    }
    let tid = table_node(&app.a11y_snapshot()).id;
    let res = app.perform_a11y(tid, A11yAction::ScrollToRow(150), None).0;
    assert_eq!(res, A11yResult::Handled);
}

fn cell_text(snap: &A11ySnapshot, row: usize, col: usize) -> &str {
    let row_node = row_node_at(snap, row);
    let cell = snap.node(row_node.children[col]).expect("cell node");
    match cell.value.as_ref() {
        Some(A11yValue::Text(text)) => text.as_str(),
        _ => panic!("expected text value on row {row} col {col}"),
    }
}

fn total_cell_bytes(snap: &A11ySnapshot) -> usize {
    snap.nodes
        .iter()
        .filter(|n| n.role == Role::Cell)
        .filter_map(|n| match n.value.as_ref() {
            Some(A11yValue::Text(t)) => Some(t.len()),
            _ => None,
        })
        .sum()
}

fn build_budget_app() -> (App, BigCellState) {
    let state = BigCellState::new();
    let model = BigCellModel {
        rows: 200,
        state: state.clone(),
    };
    let mut app = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    select_65_and_scroll_away(&mut app);
    (app, state)
}

#[test]
fn visible_and_active_rows_carry_full_values_while_offscreen_proxies_cap_at_512() {
    let (mut app, _) = build_budget_app();
    // Wheel down so active row 150 is off-screen while rows near 190 are visible.
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: 1_160.0,
        at: Point::new(40.0, 80.0),
    });
    let snap = app.a11y_snapshot();
    snap.validate().expect("valid budgeted snapshot");

    let vis_text = cell_text(&snap, 190, 0);
    assert!(vis_text.len() > 60_000 && vis_text.len() <= FULL_CAP);
    let active_text = cell_text(&snap, 150, 0);
    assert!(active_text.len() > 60_000 && active_text.len() <= FULL_CAP);

    let proxy_text = cell_text(&snap, 0, 0);
    assert_eq!(proxy_text.chars().count(), PAINT_CAP);
    assert!(proxy_text.ends_with('…'));
    assert!(total_cell_bytes(&snap) < 2 * 1024 * 1024);
}

#[test]
fn unchanged_publish_uses_cached_cell_values_until_revision_changes() {
    let (mut app, state) = build_budget_app();
    state.cell_calls.set(0);
    move_pointer(&mut app, 40.0, 80.0);
    assert_eq!(state.cell_calls.get(), 0);
    app.set_title("Steady");
    assert_eq!(state.cell_calls.get(), 0);

    state.fill.set('b');
    state.rev.set(1);
    state.cell_calls.set(0);
    move_pointer(&mut app, 45.0, 80.0);
    assert!(state.cell_calls.get() > 0);
    let snap = app.a11y_snapshot();
    assert!(cell_text(&snap, 150, 0).starts_with('b'));
    assert!(cell_text(&snap, 0, 0).starts_with('b'));

    state.cell_calls.set(0);
    move_pointer(&mut app, 50.0, 80.0);
    assert_eq!(state.cell_calls.get(), 0);
}

#[test]
fn blank_cells_publish_empty_values_for_full_rows_and_selected_proxies() {
    let state = BigCellState::new();
    state.fill.set(' ');
    let model = BigCellModel { rows: 200, state };
    let mut app = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    let table = table_node(&app.a11y_snapshot()).id;
    let _ = app.perform_a11y(table, A11yAction::ScrollToRow(150), None);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    assert_eq!(
        [cell_text(&snap, 150, 0).len(), cell_text(&snap, 0, 0).len()],
        [0, 0]
    );
    assert_eq!(total_cell_bytes(&snap), 0);
}
