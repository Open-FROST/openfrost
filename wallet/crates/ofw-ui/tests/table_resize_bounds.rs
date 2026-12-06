mod common;
mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{ModalCard, PointerProbe, TestButton};
use ofw_ui::widgets::table::Table;
use ofw_ui::{
    App, AppEffect, Column as FlexColumn, Cursor, Event, Key, Mods, MouseButton, NodeId, Point,
    Size, Theme,
};
use table_support::{
    key_press, make_app, mouse_down, mouse_up, move_pointer, sample_columns, SharedTable,
    TestModel, DATE_WIDTH, SHIFT_MODS, VIEWPORT,
};

const ALT_MODS: Mods = Mods {
    alt: true,
    ..Mods::NONE
};
const NAVY: u32 = 0xFF10_2F3B;
const WIDE: f32 = 164.0;
const WHITE: u32 = 0xFFFF_FFFF;

fn build_sample_table(id: Option<NodeId>) -> Table {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    match id {
        Some(id) => table.with_id(id),
        None => table,
    }
}

#[test]
fn dragging_first_edge_shrinks_later_columns_to_keep_edges_inside() {
    let (mut app, tbl) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 360.0, 12.0);
    app.handle(mouse_up(Point::new(360.0, 12.0), MouseButton::Left));

    let widths = tbl.borrow().column_widths();
    assert_eq!(widths, vec![244.0, 60.0, 56.0]);
    let mut edge = 0.0_f32;
    for w in widths {
        edge += w;
        assert!(edge <= VIEWPORT.w, "edge {edge} exceeded {}", VIEWPORT.w);
    }
}

#[test]
fn layout_shrinks_excess_column_widths_last_column_first() {
    let (mut app, tbl) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    app.resize(Size::new(300.0, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), vec![100.0, 140.0, 60.0]);
    app.resize(Size::new(220.0, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), vec![100.0, 64.0, 56.0]);
}

#[test]
fn keyboard_resize_shrinks_later_columns_and_stops_at_minimums() {
    let (mut app, tbl) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    app.handle(key_press(Key::Tab, Mods::NONE));
    for _ in 0..20 {
        app.handle(key_press(Key::Right, ALT_MODS));
    }
    assert_eq!(tbl.borrow().column_widths(), vec![244.0, 60.0, 56.0]);
}

#[test]
fn tab_to_body_and_shift_tab_back_ends_resize_drag() {
    let (mut app, tbl) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 125.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);

    let tab_fx = app.handle(key_press(Key::Tab, Mods::NONE));
    assert!(tab_fx.contains(&AppEffect::SetCursor(Cursor::Default)));
    app.handle(key_press(Key::Tab, SHIFT_MODS));
    move_pointer(&mut app, 220.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);
}

#[test]
fn sibling_focus_then_window_blur_resets_cursor() {
    let tbl = Rc::new(RefCell::new(build_sample_table(None)));
    let btn_id = NodeId::next();
    let btn = TestButton::new(
        btn_id,
        "Sibling",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let root = FlexColumn::new().push_flex(1.0, SharedTable(tbl)).push(btn);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    let (changed, focus_fx) = app.set_focus(Some(btn_id));
    assert!(changed);
    assert!(focus_fx.contains(&AppEffect::SetCursor(Cursor::Default)));
    let blur = app.handle(Event::FocusWindow(false));
    assert!(!blur.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn modal_open_during_drag_resets_cursor() {
    let tbl = Rc::new(RefCell::new(build_sample_table(None)));
    let modal_open = Rc::new(RefCell::new(false));
    let modal = ModalCard::new(NodeId::next(), modal_open.clone(), Rc::new(RefCell::new(0)));
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl))
        .push(modal);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    *modal_open.borrow_mut() = true;
    let modal_fx = app.update_root(|_, _| ());
    assert!(modal_fx.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn set_root_during_drag_resets_cursor() {
    let (mut app, _) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    let fx = app.set_root(Box::new(build_sample_table(None)));
    assert!(fx.contains(&AppEffect::SetCursor(Cursor::Default)));
}

#[test]
fn replaced_table_with_same_id_releases_stale_capture_on_next_pointer_event() {
    let tid = NodeId::next();
    let tbl = Rc::new(RefCell::new(build_sample_table(Some(tid))));
    let probe_pts = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(360.0, 40.0), probe_pts.clone());
    let root = FlexColumn::new()
        .push_flex(1.0, SharedTable(tbl.clone()))
        .push(probe);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(360.0, 220.0), 1.0);

    let edge = Point::new(DATE_WIDTH, 12.0);
    app.handle(mouse_down(edge, MouseButton::Left, Mods::NONE));
    let _ = app.update_root(|_, _| *tbl.borrow_mut() = build_sample_table(Some(tid)));
    move_pointer(&mut app, 200.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], DATE_WIDTH);
    move_pointer(&mut app, 60.0, 200.0);
    assert_eq!(probe_pts.borrow().len(), 1);
}

#[test]
fn resize_to_zero_during_drag_ends_capture_before_restored_move() {
    let (mut app, tbl) = make_app(build_sample_table(None), VIEWPORT, 1.0);
    app.handle(mouse_down(
        Point::new(DATE_WIDTH, 12.0),
        MouseButton::Left,
        Mods::NONE,
    ));
    move_pointer(&mut app, 125.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);

    app.resize(Size::ZERO, 1.0);
    assert_eq!(app.focus(), None);
    app.resize(VIEWPORT, 1.0);

    move_pointer(&mut app, 220.0, 12.0);
    assert_eq!(tbl.borrow().column_widths()[0], 125.0);
}

#[test]
fn width_100_sample_shrinks_below_minimums_to_keep_edges_inside() {
    let (mut app, tbl) = make_app(build_sample_table(None), Size::new(100.0, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), vec![48.0, 36.0, 16.0]);

    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths(), vec![64.0, 20.0, 16.0]);
    app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths(), vec![68.0, 16.0, 16.0]);
    app.handle(key_press(Key::Left, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths(), vec![52.0, 16.0, 16.0]);

    let hover = move_pointer(&mut app, 84.0, 12.0);
    assert!(hover.contains(&AppEffect::SetCursor(Cursor::ResizeCol)));
}

#[test]
fn table_narrower_than_floors_clips_and_keeps_keyboard_resize_and_edge_focus() {
    let (mut app, tbl) = make_app(build_sample_table(None), Size::new(30.0, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), vec![16.0, 16.0, 16.0]);

    // Navigate to clipped third column and verify right-edge focus mark and resize.
    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    app.a11y_snapshot().validate().expect("valid narrow table");
    let canvas = app.render();
    assert_eq!(canvas.pixel(29, 10), NAVY);
    assert_eq!(canvas.pixel(28, 10), NAVY);
    assert_eq!(canvas.pixel(27, 10), WHITE);
    assert_ne!(canvas.pixel(4, 0), NAVY);

    app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths()[2], 32.0);
    app.handle(key_press(Key::Left, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths()[2], 16.0);

    // Partially clipped second column also paints right-edge focus and resizes.
    app.handle(key_press(Key::Left, Mods::NONE));
    assert_eq!(app.render().pixel(29, 10), NAVY);
    app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths()[1], 32.0);
    app.handle(key_press(Key::Left, ALT_MODS));
    assert_eq!(tbl.borrow().column_widths()[1], 16.0);
}

/// `narrow_then_widen` leaves columns of 68, 16 and 16 points in a table `WIDE` points wide.
fn narrow_then_widen() -> (App, Rc<RefCell<Table>>) {
    let (mut app, tbl) = make_app(build_sample_table(None), Size::new(100.0, 180.0), 1.0);
    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, ALT_MODS));
    app.handle(key_press(Key::Right, ALT_MODS));
    app.resize(Size::new(WIDE, 180.0), 1.0);
    assert_eq!(tbl.borrow().column_widths(), vec![68.0, 16.0, 16.0]);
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
