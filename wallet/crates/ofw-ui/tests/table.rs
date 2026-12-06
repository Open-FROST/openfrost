mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yResult, App, AppEffect, Cursor, Event, Key, Mods, MouseButton, Point,
    SortDirection,
};
use table_support::{
    assert_headers_and_cells, assert_hostile_cell_isolated, assert_sort_and_selection_a11y,
    build_action_app, click_header, focus_table_body, header_pixels, key_press, make_app,
    mouse_down, mouse_up, move_pointer, release_pending_destroyed, row_node_at, sample_columns,
    table_node, TestModel, AMOUNT_WIDTH, CMD_MODS, DATE_MIN_WIDTH, DATE_WIDTH, LABEL_WIDTH,
    SHIFT_MODS, VIEWPORT,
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
    assert!(calls.get() <= 4 * (visible + 2) * col_count);

    calls.set(0);
    let _ = app.render();
    assert!(calls.get() > 0 && calls.get() <= (visible + 2) * col_count);

    let before_scroll = tbl.borrow().scroll_offset();
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: 13.0,
        at: Point::new(40.0, 80.0),
    });
    assert!(tbl.borrow().scroll_offset() > before_scroll);
    calls.set(0);
    let _ = app.render();
    assert!(calls.get() > 0 && calls.get() <= (visible + 2) * col_count);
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

#[test]
fn pointer_clicks_select_cmd_toggle_and_shift_range() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(8, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());
    let row_pt = |r: usize| Point::new(40.0, hh + (r as f32 + 0.5) * rh);

    app.handle(mouse_down(row_pt(1), MouseButton::Left, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![1]);

    app.handle(mouse_down(row_pt(3), MouseButton::Left, CMD_MODS));
    assert_eq!(tbl.borrow().selected(), vec![1, 3]);
    app.handle(mouse_down(row_pt(1), MouseButton::Left, CMD_MODS));
    assert_eq!(tbl.borrow().selected(), vec![3]);

    app.handle(mouse_down(row_pt(0), MouseButton::Left, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![0, 1, 2, 3]);

    app.handle(mouse_down(row_pt(2), MouseButton::Left, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![2]);
}

#[test]
fn keyboard_moves_extends_selection_activates_and_opens_menu() {
    let activated = Rc::new(RefCell::new(Vec::new()));
    let menus = Rc::new(RefCell::new(Vec::new()));
    let (mut app, tbl) = build_action_app(activated.clone(), menus.clone());

    focus_table_body(&mut app);
    assert_keyboard_selection(&mut app, &tbl);

    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![18]);

    app.handle(key_press(Key::Menu, Mods::NONE));
    app.handle(key_press(Key::F10, SHIFT_MODS));
    app.handle(mouse_down(
        Point::new(50.0, 55.0),
        MouseButton::Right,
        Mods::NONE,
    ));
    let log = menus.borrow();
    assert_eq!(log.len(), 3);
    assert_eq!((log[0].0, log[1].0), (18, 18));
    assert!(log[0].1.x >= 10.0 && log[0].1.y >= 10.0 + tbl.borrow().header_height());
    assert_eq!(log[2].1, Point::new(50.0, 55.0));
    drop(log);
    table_support::assert_row_a11y_callbacks(&mut app, &activated, &menus);
}

fn assert_keyboard_selection(app: &mut App, tbl: &Rc<RefCell<Table>>) {
    app.handle(key_press(Key::Home, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![0]);
    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![1]);
    app.handle(key_press(Key::Down, SHIFT_MODS));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![1, 2, 3]);
    app.handle(key_press(Key::Up, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![1, 2]);
    app.handle(key_press(Key::PageDown, Mods::NONE));
    assert!(tbl.borrow().selected()[0] > 2);
    app.handle(key_press(Key::End, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![19]);
    app.handle(key_press(Key::PageUp, SHIFT_MODS));
    assert!(tbl.borrow().selected().len() > 1 && tbl.borrow().selected().contains(&19));
    app.handle(key_press(Key::End, Mods::NONE));
    app.handle(key_press(Key::Up, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![18]);
}

#[test]
fn accessibility_snapshot_covers_metadata_relations_active_descendant_and_scroll_to() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, calls, sorts)),
    )
    .with_name("Transactions");
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);

    let s0 = app.a11y_snapshot();
    s0.validate().expect("initial table snapshot valid");
    assert_headers_and_cells(&s0, 20, 3);
    assert_eq!(s0.active_descendant, Some(row_node_at(&s0, 0).id));

    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(
        app.a11y_snapshot().active_descendant,
        Some(row_node_at(&app.a11y_snapshot(), 1).id)
    );
    assert_offscreen_scroll_to(&mut app);
    assert_sort_and_selection_a11y(&mut app, &tbl);
}

#[test]
fn row_node_ids_stay_stable_across_distant_scrolling_and_empty_tables_validate() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(10_000, calls, sorts)),
    );
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);
    let first_id = row_node_at(&app.a11y_snapshot(), 0).id;

    app.handle(key_press(Key::End, Mods::NONE));
    release_pending_destroyed(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    release_pending_destroyed(&mut app);
    let snap = app.a11y_snapshot();
    snap.validate().expect("valid after round-trip scroll");
    assert_eq!(row_node_at(&snap, 0).id, first_id);

    let (ec, es) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let empty = Table::new(sample_columns(), Box::new(TestModel::generated(0, ec, es)));
    let (empty_app, _) = make_app(empty, VIEWPORT, 1.0);
    let empty_snap = empty_app.a11y_snapshot();
    empty_snap.validate().expect("empty table valid");
    assert_eq!(
        table_node(&empty_snap).description.as_deref(),
        Some("No rows")
    );
}

fn assert_offscreen_scroll_to(app: &mut App) {
    let before = app.a11y_snapshot();
    let off = row_node_at(&before, 17);
    let off_id = off.id;
    let clip = off.clip.expect("row clipped to body");
    assert!(off.bounds.y >= clip.bottom());
    assert!(off.actions.scroll_to);

    let (res, _) = app.perform_a11y(off_id, A11yAction::ScrollTo, None);
    assert_eq!(res, A11yResult::Handled);
    let after = app.a11y_snapshot();
    after.validate().expect("valid after scroll_to");
    let now = after.node(off_id).expect("same row id after scroll_to");
    assert!(now.bounds.y >= clip.y && now.bounds.bottom() <= clip.bottom());
    assert_eq!(now.children.len(), 3);
}
