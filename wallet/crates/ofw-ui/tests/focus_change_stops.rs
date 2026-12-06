//! These tests verify that `App::focus_changes` counts focus moves between one widget's focus
//! stops, and a focused stop that leaves the focus order, using the table's header and body stops.

mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{App, Key, Mods, Size, Widget};
use table_support::{key_press, make_app, sample_columns, TestModel, VIEWPORT};

fn table_app() -> (App, Rc<RefCell<Table>>) {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(5, calls, sorts);
    make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0)
}

fn tab(app: &mut App, mods: Mods) {
    let _ = app.handle(key_press(Key::Tab, mods));
}

#[test]
fn tab_between_header_and_body_stops_counts_each_move() {
    let (mut app, tbl) = table_app();
    let body = tbl.borrow().id();
    tab(&mut app, Mods::NONE);
    let header = app.focus().expect("the header stop takes focus first");
    assert_ne!(header, body);
    let at_header = app.focus_changes();

    tab(&mut app, Mods::NONE);
    assert_eq!(app.focus(), Some(body));
    let at_body = app.focus_changes();
    assert!(at_body > at_header);

    let back = Mods {
        shift: true,
        ..Mods::NONE
    };
    tab(&mut app, back);
    assert_eq!(app.focus(), Some(header));
    assert!(app.focus_changes() > at_body);
}

#[test]
fn focused_body_stop_leaving_the_focus_order_counts_as_a_change() {
    let (mut app, tbl) = table_app();
    tab(&mut app, Mods::NONE);
    tab(&mut app, Mods::NONE);
    assert_eq!(app.focus(), Some(tbl.borrow().id()));
    let before = app.focus_changes();

    // A window as tall as the header leaves the body no height, so the body stop disappears.
    let header_only = Size::new(VIEWPORT.w, tbl.borrow().header_height());
    app.resize(header_only, 1.0);
    assert!(!tbl.borrow().focus_stops().contains(&tbl.borrow().id()));
    assert_ne!(app.focus(), Some(tbl.borrow().id()));
    assert!(app.focus_changes() > before);
}
