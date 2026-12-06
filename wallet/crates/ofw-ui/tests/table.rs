mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{App, AppEffect, Cursor, Event, Mods, MouseButton, Point, Rect, SortDirection};
use table_support::{
    make_app, mouse_down, mouse_up, sample_columns, TestModel, AMOUNT_WIDTH, DATE_MIN_WIDTH,
    DATE_WIDTH, LABEL_WIDTH, VIEWPORT,
};

#[test]
fn ten_thousand_row_table_paints_at_most_visible_plus_two_rows() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let cols = sample_columns();
    let col_count = cols.len();
    let table = Table::new(
        cols,
        Box::new(TestModel::generated(10_000, calls.clone(), sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    assert_eq!(
        tbl.borrow().column_widths(),
        vec![DATE_WIDTH, LABEL_WIDTH, AMOUNT_WIDTH]
    );
    let visible =
        ((VIEWPORT.h - tbl.borrow().header_height()) / tbl.borrow().row_height()).floor() as usize;

    calls.set(0);
    let _ = app.render();
    assert!(calls.get() > 0 && calls.get() <= (visible + 2) * col_count);

    app.handle(Event::Scroll {
        dx: 0.0,
        dy: 13.0,
        at: Point::new(40.0, 80.0),
    });
    calls.set(0);
    let _ = app.render();
    assert!(calls.get() <= (visible + 2) * col_count);
}

#[test]
fn hostile_ten_thousand_character_rtl_label_stays_inside_its_cell() {
    let hostile = "pay Bob\u{202E}\n99 BTC ".repeat(700);
    assert!(hostile.chars().count() >= 10_000);
    for scale in [1.0_f32, 2.0_f32] {
        assert_hostile_cell_isolated(&hostile, scale);
    }
}

#[test]
fn clicking_sortable_headers_toggles_direction_and_skips_unsortable() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts.clone())),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    let unsorted_hdr = header_pixels(&mut app, &tbl);

    click_header(&mut app, 40.0);
    let asc_hdr = header_pixels(&mut app, &tbl);
    assert_ne!(asc_hdr, unsorted_hdr);

    click_header(&mut app, 40.0);
    let desc_hdr = header_pixels(&mut app, &tbl);
    assert_ne!(desc_hdr, asc_hdr);

    click_header(&mut app, 160.0);
    click_header(&mut app, 300.0);
    assert_eq!(*sorts.borrow(), vec![(0, true), (0, false), (2, true)]);
    assert_eq!(
        tbl.borrow().sort_state(),
        Some((2, SortDirection::Ascending))
    );
}

#[test]
fn dragging_header_edge_resizes_column_and_clamps_to_min_width() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts.clone())),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    let hover = move_pointer(&mut app, DATE_WIDTH, 12.0);
    assert!(hover.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));

    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 155.0, 60.0);
    assert_eq!(
        tbl.borrow().column_widths(),
        vec![155.0, LABEL_WIDTH, AMOUNT_WIDTH]
    );

    move_pointer(&mut app, 8.0, 60.0);
    app.handle(mouse_up(Point::new(8.0, 60.0), MouseButton::Left));
    move_pointer(&mut app, 200.0, 12.0);
    assert_eq!(
        tbl.borrow().column_widths(),
        vec![DATE_MIN_WIDTH, LABEL_WIDTH, AMOUNT_WIDTH]
    );
    assert!(sorts.borrow().is_empty());
}

fn move_pointer(app: &mut App, x: f32, y: f32) -> Vec<AppEffect> {
    app.handle(Event::MouseMove {
        at: Point::new(x, y),
        mods: Mods::NONE,
    })
}

fn click_header(app: &mut App, x: f32) {
    let at = Point::new(x, 12.0);
    app.handle(mouse_down(at, MouseButton::Left, Mods::NONE));
    app.handle(mouse_up(at, MouseButton::Left));
}

fn header_pixels(app: &mut App, tbl: &Rc<RefCell<Table>>) -> Vec<u32> {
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

fn assert_hostile_cell_isolated(hostile: &str, scale: f32) {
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
