mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::TestButton;
use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{
    A11yAction, A11yResult, App, Column as FlexColumn, Event, Key, Mods, NodeId, Point, Size, Theme,
};
use table_support::{
    focus_table_body, key_press, make_app, row_node_at, sample_columns, table_node, SharedTable,
    TestModel, VIEWPORT,
};

struct CountRowsModel(usize);

impl TableModel for CountRowsModel {
    fn rows(&self) -> usize {
        self.0
    }
    fn revision(&self) -> u64 {
        0
    }
    fn row_key(&self, row: usize) -> u64 {
        row as u64
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        usize::try_from(key).ok().filter(|&r| r < self.0)
    }
    fn cell(&self, row: usize, col: usize) -> String {
        format!("{row}:{col}")
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

struct ShiftingModel {
    offset: Rc<Cell<usize>>,
    rev: Rc<Cell<u64>>,
}

impl TableModel for ShiftingModel {
    fn rows(&self) -> usize {
        40 + self.offset.get()
    }
    fn revision(&self) -> u64 {
        self.rev.get()
    }
    fn row_key(&self, row: usize) -> u64 {
        let off = self.offset.get();
        if row < off {
            10_000 + row as u64
        } else {
            (row - off) as u64
        }
    }
    fn cell(&self, row: usize, col: usize) -> String {
        format!("{row}:{col}")
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn table_with_sibling(rows: usize) -> (App, Rc<RefCell<Table>>, NodeId) {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(rows, calls, sorts);
    let tbl = Rc::new(RefCell::new(Table::new(sample_columns(), Box::new(model))));
    let btn_id = NodeId::next();
    let btn = TestButton::new(
        btn_id,
        "Sibling",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(btn);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);
    (app, tbl, btn_id)
}

#[test]
fn wheel_scroll_survives_update_root_sibling_a11y_and_text_scale() {
    let (mut app, tbl, btn_id) = table_with_sibling(40);
    let rh = tbl.borrow().row_height();
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: rh * 6.0,
        at: Point::new(40.0, 80.0),
    });
    let scrolled = tbl.borrow().scroll_offset();
    assert!(scrolled > 0.0);

    let _ = app.update_root(|_, _| ());
    assert_eq!(tbl.borrow().scroll_offset(), scrolled);
    assert_eq!(
        app.perform_a11y(btn_id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(tbl.borrow().scroll_offset(), scrolled);

    app.set_theme(Theme::light().with_text_scale(1.5));
    let snap = app.a11y_snapshot();
    let top_row = row_node_at(&snap, 6);
    assert_eq!(top_row.bounds.y, top_row.clip.unwrap().y);
}

#[test]
fn million_row_scroll_to_row_aligns_without_header_clip() {
    let table = Table::new(sample_columns(), Box::new(CountRowsModel(1_000_000)));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::End, Mods::NONE));
    let tid = table_node(&app.a11y_snapshot()).id;
    assert_eq!(
        app.perform_a11y(tid, A11yAction::ScrollToRow(999_991), None)
            .0,
        A11yResult::Handled
    );
    let snap = app.a11y_snapshot();
    let row = row_node_at(&snap, 999_991);
    let clip = row.clip.expect("body clip");
    assert_eq!(row.bounds.y, tbl.borrow().header_height());
    assert!(row.bounds.y >= clip.y && row.bounds.bottom() <= clip.bottom());
}

#[test]
fn usize_max_end_paints_and_publishes_last_row_in_view() {
    let table = Table::new(sample_columns(), Box::new(CountRowsModel(usize::MAX)));
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::End, Mods::NONE));

    let snap = app.a11y_snapshot();
    snap.validate().expect("valid snapshot at usize::MAX End");
    let last = row_node_at(&snap, usize::MAX - 1);
    let clip = last.clip.expect("body clip");
    assert_eq!(last.children.len(), 3);
    assert!(last.bounds.y >= clip.y && last.bounds.bottom() <= clip.bottom());

    let y = (last.bounds.y + last.bounds.h * 0.5) as u32;
    let canvas = app.render();
    assert_eq!(canvas.pixel(40, y), 0xFF8D_D4DA);
}

#[test]
fn model_revision_scrolls_active_only_when_previously_in_view() {
    let (offset, rev) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let model = ShiftingModel {
        offset: offset.clone(),
        rev: rev.clone(),
    };
    let (mut app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);

    offset.set(20);
    rev.set(1);
    let _ = app.update_root(|_, _| ());
    let snap = app.a11y_snapshot();
    let r20 = row_node_at(&snap, 20);
    let clip = r20.clip.unwrap();
    assert!(r20.bounds.y >= clip.y && r20.bounds.bottom() <= clip.bottom());

    app.handle(Event::Scroll {
        dx: 0.0,
        dy: -500.0,
        at: Point::new(40.0, 80.0),
    });
    let kept = tbl.borrow().scroll_offset();
    offset.set(25);
    rev.set(2);
    let _ = app.update_root(|_, _| ());
    assert_eq!(tbl.borrow().scroll_offset(), kept);
}
