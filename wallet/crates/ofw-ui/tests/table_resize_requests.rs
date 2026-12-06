//! A column resize moves a width only in the direction it asks for, and every edge stays inside a
//! table that widened after a narrow layout.

mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{App, Key, Mods, MouseButton, Point, Size};
use table_support::{
    key_press, make_app, mouse_down, mouse_up, move_pointer, sample_columns, TestModel,
};

const ALT_MODS: Mods = Mods {
    alt: true,
    ..Mods::NONE
};
const WIDE: f32 = 164.0;
const NARROW_WIDTHS: [f32; 3] = [68.0, 16.0, 16.0];

fn build_sample_table() -> Table {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    )
}

/// `narrow_then_widen` leaves columns of 68, 16 and 16 points in a table `WIDE` points wide.
fn narrow_then_widen() -> (App, Rc<RefCell<Table>>) {
    let (mut app, tbl) = make_app(build_sample_table(), Size::new(100.0, 180.0), 1.0);
    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, ALT_MODS));
    app.handle(key_press(Key::Right, ALT_MODS));
    app.resize(Size::new(WIDE, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), NARROW_WIDTHS.to_vec());
    (app, tbl)
}

#[test]
fn widened_table_keeps_last_edge_inside_after_raising_narrow_columns() {
    let (mut app, tbl) = narrow_then_widen();
    for _ in 0..2 {
        app.handle(key_press(Key::Right, Mods::NONE));
        app.handle(key_press(Key::Right, ALT_MODS));
    }
    let widths = tbl.borrow().column_widths();
    assert_eq!(widths, vec![68.0, 32.0, 56.0]);
    assert!(widths.iter().sum::<f32>() <= WIDE);
}

fn assert_first_column_kept_inside(tbl: &Rc<RefCell<Table>>) {
    let widths = tbl.borrow().column_widths();
    assert!(widths[0] >= 68.0, "column 0 narrowed: {widths:?}");
    assert!(
        widths.iter().sum::<f32>() <= WIDE,
        "edge outside: {widths:?}"
    );
}

#[test]
fn a_resize_never_moves_a_width_against_its_direction() {
    let (mut app, tbl) = narrow_then_widen();
    app.handle(key_press(Key::Right, ALT_MODS));
    assert_first_column_kept_inside(&tbl);

    let (mut app_drag, tbl_drag) = narrow_then_widen();
    app_drag.handle(mouse_down(
        Point::new(68.0, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app_drag, 100.0, 12.0);
    app_drag.handle(mouse_up(Point::new(100.0, 12.0), MouseButton::Left));
    assert_first_column_kept_inside(&tbl_drag);

    // Option+Left on column 2 asks to shrink, so the column stays below its 56-point minimum.
    app.handle(key_press(Key::Right, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    app.handle(key_press(Key::Left, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths()[2], 16.0);
}

/// `drag_edge` presses the right edge of the column ending at `edge_x`, moves through `xs` with one
/// point of vertical jitter and releases at the last point.
fn drag_edge(app: &mut App, edge_x: f32, xs: &[f32]) {
    app.handle(mouse_down(
        Point::new(edge_x, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    for &x in xs {
        move_pointer(app, x, 13.0);
    }
    let last = xs.last().copied().unwrap_or(edge_x);
    app.handle(mouse_up(Point::new(last, 13.0), MouseButton::Left));
}

#[test]
fn a_zero_or_non_finite_resize_request_keeps_every_width() {
    let cases: [(f32, &[f32]); 5] = [
        (68.0, &[68.0, 100.0]),
        (68.0, &[100.0, 68.0]),
        (68.0, &[f32::NAN]),
        (100.0, &[f32::NAN]),
        (100.0, &[f32::INFINITY]),
    ];
    for (edge_x, xs) in cases {
        let (mut app, tbl) = narrow_then_widen();
        drag_edge(&mut app, edge_x, xs);
        let widths = tbl.borrow().column_widths();
        assert!(
            widths[0] >= 68.0,
            "column 0 narrowed: {edge_x} {xs:?} {widths:?}"
        );
        assert!(
            widths[2] <= 16.0,
            "column 2 widened: {edge_x} {xs:?} {widths:?}"
        );
        assert!(
            widths.iter().sum::<f32>() <= WIDE,
            "edge outside: {widths:?}"
        );
    }
}
