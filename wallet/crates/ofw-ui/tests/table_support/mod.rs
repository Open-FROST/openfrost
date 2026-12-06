//! Shared table test model and wrapper helpers for `tests/table.rs`.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Size, Theme, Widget,
};

pub const VIEWPORT: Size = Size::new(360.0, 180.0);
pub const DATE_WIDTH: f32 = 100.0;
pub const DATE_MIN_WIDTH: f32 = 48.0;
pub const LABEL_WIDTH: f32 = 140.0;
pub const LABEL_MIN_WIDTH: f32 = 60.0;
pub const AMOUNT_WIDTH: f32 = 120.0;
pub const AMOUNT_MIN_WIDTH: f32 = 56.0;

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
            calls,
            sorts,
        }
    }

    pub fn set_cell(&mut self, row: usize, col: usize, text: String) {
        self.records[row].1[col] = text;
    }
}

impl TableModel for TestModel {
    fn rows(&self) -> usize {
        self.records.len()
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

pub fn key_press(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}
