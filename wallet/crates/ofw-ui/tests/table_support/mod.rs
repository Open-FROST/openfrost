//! Shared table test model and wrapper helpers for `tests/table.rs`.

#![allow(dead_code, unused_imports)]

pub mod a11y;
pub mod counting;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use a11y::{
    assert_headers_and_cells, assert_row_a11y_callbacks, assert_sort_and_selection_a11y,
    release_pending_destroyed, row_node_at, table_node,
};
use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, AppEffect, Column as FlexColumn, Event,
    EventCx, Handled, Key, LayoutCx, Mods, MouseButton, NodeId, Padding, PaintCx, Point, Rect,
    Size, Theme, Widget,
};

pub const VIEWPORT: Size = Size::new(360.0, 180.0);
pub const DATE_WIDTH: f32 = 100.0;
pub const DATE_MIN_WIDTH: f32 = 48.0;
pub const LABEL_WIDTH: f32 = 140.0;
pub const LABEL_MIN_WIDTH: f32 = 60.0;
pub const AMOUNT_WIDTH: f32 = 120.0;
pub const AMOUNT_MIN_WIDTH: f32 = 56.0;
pub const CMD_MODS: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
pub const SHIFT_MODS: Mods = Mods {
    shift: true,
    ..Mods::NONE
};

pub struct SharedTable(pub Rc<RefCell<Table>>);

impl Widget for SharedTable {
    fn id(&self) -> NodeId {
        self.0.borrow().id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.0.borrow_mut().layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.0.borrow().paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.0.borrow_mut().event(cx, ev)
    }
    fn focusable(&self) -> bool {
        self.0.borrow().focusable()
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.0.borrow().focus_stops()
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.0.borrow().build_a11y(builder)
    }
    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.0.borrow_mut().perform_a11y(id, action, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct TestModel {
    records: Vec<(u64, [String; 3])>,
    revision: u64,
    calls: Rc<Cell<usize>>,
    sorts: Rc<RefCell<Vec<(usize, bool)>>>,
}

impl TestModel {
    pub fn generated(
        count: usize,
        calls: Rc<Cell<usize>>,
        sorts: Rc<RefCell<Vec<(usize, bool)>>>,
    ) -> TestModel {
        let records = (0..count)
            .map(|i| {
                let key = (i as u64) + 1_000;
                let cells = [
                    format!("2026-12-{:02}", ((count - i) % 28) + 1),
                    format!("Payment {i:04}"),
                    format!("{:06} sats", (i * 137) % 100_000),
                ];
                (key, cells)
            })
            .collect();
        TestModel {
            records,
            revision: 0,
            calls,
            sorts,
        }
    }

    pub fn set_cell(&mut self, row: usize, col: usize, text: String) {
        self.records[row].1[col] = text;
        self.revision = self.revision.wrapping_add(1);
    }
}

impl TableModel for TestModel {
    fn rows(&self) -> usize {
        self.records.len()
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn row_key(&self, row: usize) -> u64 {
        self.records[row].0
    }
    fn cell(&self, row: usize, col: usize) -> String {
        self.calls.set(self.calls.get() + 1);
        self.records[row].1[col].clone()
    }
    fn sort(&mut self, col: usize, ascending: bool) {
        self.sorts.borrow_mut().push((col, ascending));
        self.records.sort_by(|a, b| {
            let ord = a.1[col].cmp(&b.1[col]).then_with(|| a.0.cmp(&b.0));
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
        self.revision = self.revision.wrapping_add(1);
    }
}

pub fn sample_columns() -> Vec<Column> {
    vec![
        Column {
            title: "Date".to_string(),
            width: DATE_WIDTH,
            min_width: DATE_MIN_WIDTH,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Label".to_string(),
            width: LABEL_WIDTH,
            min_width: LABEL_MIN_WIDTH,
            align: Align::Center,
            sortable: false,
        },
        Column {
            title: "Amount".to_string(),
            width: AMOUNT_WIDTH,
            min_width: AMOUNT_MIN_WIDTH,
            align: Align::Right,
            sortable: true,
        },
    ]
}

pub fn make_app(table: Table, size: Size, scale: f32) -> (App, Rc<RefCell<Table>>) {
    let handle = Rc::new(RefCell::new(table));
    let mut app = App::new(Box::new(SharedTable(handle.clone())), Theme::light());
    app.resize(size, scale);
    (app, handle)
}

pub fn mouse_down(at: Point, button: MouseButton, mods: Mods) -> Event {
    Event::MouseDown {
        at,
        button,
        mods,
        clicks: 1,
    }
}

pub fn mouse_up(at: Point, button: MouseButton) -> Event {
    Event::MouseUp {
        at,
        button,
        mods: Mods::NONE,
    }
}

pub fn move_pointer(app: &mut App, x: f32, y: f32) -> Vec<AppEffect> {
    app.handle(Event::MouseMove {
        at: Point::new(x, y),
        mods: Mods::NONE,
    })
}

pub fn click_header(app: &mut App, x: f32) {
    let at = Point::new(x, 12.0);
    app.handle(mouse_down(at, MouseButton::Left, Mods::NONE));
    app.handle(mouse_up(at, MouseButton::Left));
}

pub fn key_press(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

pub fn focus_table_body(app: &mut App) {
    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Tab, Mods::NONE));
}

pub fn header_pixels(app: &mut App, tbl: &Rc<RefCell<Table>>) -> Vec<u32> {
    let h = tbl.borrow().header_height() as u32;
    let c = app.render();
    let mut out = Vec::new();
    for y in 0..h.min(c.height()) {
        for x in 0..c.width() {
            out.push(c.pixel(x, y));
        }
    }
    out
}

pub fn assert_hostile_cell_isolated(hostile: &str, scale: f32) {
    let (mut short_app, tbl) = build_label_app("Coffee", scale);
    let (mut hostile_app, _) = build_label_app(hostile, scale);
    let (header_h, row_h) = (tbl.borrow().header_height(), tbl.borrow().row_height());
    let cell_dev = Rect::new(DATE_WIDTH, header_h, LABEL_WIDTH, row_h).to_device(scale);
    let short_px = short_app.render();
    let hostile_px = hostile_app.render();
    let mut changed_inside = 0usize;
    for y in 0..short_px.height() {
        for x in 0..short_px.width() {
            let inside = (x as f32) >= cell_dev.x
                && (x as f32) < cell_dev.x + cell_dev.w
                && (y as f32) >= cell_dev.y
                && (y as f32) < cell_dev.y + cell_dev.h;
            if inside {
                changed_inside += usize::from(short_px.pixel(x, y) != hostile_px.pixel(x, y));
            } else {
                assert_eq!(
                    short_px.pixel(x, y),
                    hostile_px.pixel(x, y),
                    "at ({x}, {y})"
                );
            }
        }
    }
    assert!(changed_inside > 0);
}

fn build_label_app(label: &str, scale: f32) -> (App, Rc<RefCell<Table>>) {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut model = TestModel::generated(6, calls, sorts);
    model.set_cell(0, 1, label.to_string());
    let table = Table::new(sample_columns(), Box::new(model));
    make_app(table, VIEWPORT, scale)
}

pub fn build_action_app(
    activated: Rc<RefCell<Vec<usize>>>,
    menus: Rc<RefCell<Vec<(usize, Point)>>>,
) -> (App, Rc<RefCell<Table>>) {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, calls, sorts)),
    )
    .on_activate(move |row| activated.borrow_mut().push(row))
    .on_context_menu(move |row, pt| menus.borrow_mut().push((row, pt)));
    let handle = Rc::new(RefCell::new(table));
    let root = FlexColumn::new()
        .padding(Padding::all(10.0))
        .push_flex(1.0, SharedTable(handle.clone()));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(380.0, 200.0), 1.0);
    (app, handle)
}
