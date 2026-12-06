mod table_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{A11yAction, A11yResult, Key, Mods, MouseButton, Point};
use table_support::counting::{counting_app, scan_app, Counters};
use table_support::{
    focus_table_body, key_press, mouse_down, mouse_up, move_pointer, row_node_at, table_node,
    CMD_MODS, SHIFT_MODS,
};

const MILLION: usize = 1_000_000;
const VISIBLE_CALL_BUDGET: usize = 300;
/// This row stays outside the 65 selected rows, and its record moves near the end on reversal.
const UNSELECTED_ROW: usize = 100;
/// A Shift move resolves its anchor and target rows and removes or adds one row.
const SHIFT_MOVE_CALLS: usize = 3;
const CMD_SHIFT_MODS: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn select_65_rows(app: &mut ofw_ui::App, tbl: &Rc<RefCell<Table>>) {
    focus_table_body(app);
    app.handle(key_press(Key::Home, Mods::NONE));
    while tbl.borrow().selected().len() < 65 {
        let remaining = 65 - tbl.borrow().selected().len();
        let key = if remaining >= 5 {
            Key::PageDown
        } else {
            Key::Down
        };
        app.handle(key_press(key, SHIFT_MODS));
    }
    assert_eq!(tbl.borrow().selected().len(), 65);
}

fn assert_o_visible(counters: &Counters) {
    assert_eq!(counters.row_for_key.get(), 0);
    assert!(counters.row_key.get() <= VISIBLE_CALL_BUDGET);
}

#[test]
fn unchanged_million_row_table_with_65_selected_stays_o_visible() {
    let (mut app, tbl, counters) = counting_app(MILLION);
    select_65_rows(&mut app, &tbl);
    let tid = table_node(&app.a11y_snapshot()).id;
    let scroll = app.perform_a11y(tid, A11yAction::ScrollToRow(500_000), None);
    assert_eq!(scroll.0, A11yResult::Handled);

    counters.reset();
    let _ = app.update_root(|_, _| ());
    assert_o_visible(&counters);

    counters.reset();
    move_pointer(&mut app, 40.0, 80.0);
    assert_o_visible(&counters);

    counters.reset();
    app.set_title("Updated");
    assert_o_visible(&counters);
}

#[test]
fn revision_bump_reconciles_once_and_next_unchanged_event_makes_none() {
    let (mut app, tbl, counters) = counting_app(MILLION);
    select_65_rows(&mut app, &tbl);

    // Bumping the revision triggers one scan reconcile for >64 selected rows.
    counters.bump_rev();
    counters.reset();
    move_pointer(&mut app, 40.0, 80.0);
    let calls = counters.row_key.get();
    assert!(
        (MILLION..=MILLION + VISIBLE_CALL_BUDGET).contains(&calls),
        "expected one scan plus visible lookups, got {calls}"
    );
    assert_eq!(counters.row_for_key.get(), 0);

    // The next unchanged event and queries do not reconcile again.
    counters.reset();
    move_pointer(&mut app, 45.0, 80.0);
    assert_o_visible(&counters);

    counters.reset();
    assert_eq!(tbl.borrow().selected().len(), 65);
    assert_eq!(tbl.borrow().selected_keys().len(), 65);
    assert_eq!(counters.row_key.get(), 0);
    assert_eq!(counters.row_for_key.get(), 0);
}

#[test]
fn revision_bump_with_small_selection_uses_row_for_key_without_scanning() {
    let (mut app, tbl, counters) = counting_app(MILLION);
    let tid = table_node(&app.a11y_snapshot()).id;
    assert_eq!(
        app.perform_a11y(tid, A11yAction::ScrollToRow(900_000), None)
            .0,
        A11yResult::Handled
    );
    focus_table_body(&mut app);
    app.handle(key_press(Key::Space, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![900_000]);

    counters.bump_rev();
    counters.reset();
    move_pointer(&mut app, 40.0, 80.0);
    assert!(counters.row_for_key.get() <= 3);
    assert!(counters.row_key.get() <= VISIBLE_CALL_BUDGET);

    counters.reset();
    move_pointer(&mut app, 45.0, 80.0);
    assert_eq!(counters.row_for_key.get(), 0);
    assert!(counters.row_key.get() <= VISIBLE_CALL_BUDGET);
}

#[test]
fn shift_range_over_million_rows_costs_o_rows_changed_per_event() {
    let (mut app, tbl, counters) = counting_app(MILLION);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::End, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected().len(), MILLION);

    for _ in 0..5 {
        counters.reset();
        app.handle(key_press(Key::Up, SHIFT_MODS));
        assert_o_visible(&counters);
    }
    assert_eq!(tbl.borrow().selected().len(), MILLION - 5);

    for key in [Key::PageUp, Key::Down] {
        counters.reset();
        app.handle(key_press(key, SHIFT_MODS));
        assert_o_visible(&counters);
    }
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());
    counters.reset();
    app.handle(mouse_down(
        Point::new(40.0, hh + rh * 0.5),
        MouseButton::Left,
        SHIFT_MODS,
    ));
    assert_o_visible(&counters);
}

#[test]
fn incremental_shift_range_handles_anchor_crossing_and_additive_clicks() {
    let (mut app, tbl, _) = counting_app(20);
    let tid = table_node(&app.a11y_snapshot()).id;
    let _ = app.perform_a11y(tid, A11yAction::ScrollToRow(10), None);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Space, Mods::NONE));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![10, 11, 12]);

    // Cross the anchor upwards: 11 and 12 drop while 9 joins.
    for _ in 0..3 {
        app.handle(key_press(Key::Up, SHIFT_MODS));
    }
    assert_eq!(tbl.borrow().selected(), vec![9, 10]);

    // Cmd+click row 14 then Shift+Down replaces non-contiguous selection cleanly.
    let _ = app.perform_a11y(tid, A11yAction::ScrollToRow(14), None);
    app.handle(key_press(Key::Space, CMD_MODS));
    assert_eq!(tbl.borrow().selected(), vec![9, 10, 14]);
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![14, 15]);
}

#[test]
fn additive_click_that_changes_nothing_keeps_the_next_shift_move_incremental() {
    let (mut app, tbl, counters) = counting_app(MILLION);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::End, SHIFT_MODS));
    let last = row_node_at(&app.a11y_snapshot(), MILLION - 1).bounds;
    let at = Point::new(40.0, last.y + last.h * 0.5);
    app.handle(mouse_down(at, MouseButton::Left, CMD_SHIFT_MODS));
    app.handle(mouse_up(at, MouseButton::Left));
    assert_eq!(tbl.borrow().selected().len(), MILLION);

    counters.reset();
    app.handle(key_press(Key::Up, SHIFT_MODS));
    let shift_up = counters.row_key.get();
    // A publish with no change gives the publish's own share of the calls.
    counters.reset();
    let _ = app.update_root(|_, _| ());
    let publish = counters.row_key.get();
    assert!(
        shift_up <= publish + SHIFT_MOVE_CALLS,
        "Shift+Up made {shift_up} calls beside a {publish}-call publish"
    );
    assert_eq!(tbl.borrow().selected().len(), MILLION - 1);
}

#[test]
fn large_selection_reconcile_finds_unselected_active_and_anchor_in_the_same_scan() {
    let (mut app, tbl, counters) = scan_app(MILLION);
    select_65_rows(&mut app, &tbl);
    let tid = table_node(&app.a11y_snapshot()).id;
    let scroll = app.perform_a11y(tid, A11yAction::ScrollToRow(UNSELECTED_ROW), None);
    assert_eq!(scroll.0, A11yResult::Handled);

    counters.reverse();
    counters.reset();
    move_pointer(&mut app, 40.0, 80.0);
    let calls = counters.row_key.get();
    assert!(
        (MILLION..=MILLION + VISIBLE_CALL_BUDGET).contains(&calls),
        "expected one scan plus visible lookups, got {calls}"
    );

    // The record of row 100 now sits at row 999,899, and both references followed it.
    let moved = MILLION - 1 - UNSELECTED_ROW;
    let snap = app.a11y_snapshot();
    assert_eq!(snap.active_descendant, Some(row_node_at(&snap, moved).id));
    assert_eq!(tbl.borrow().selected().len(), 65);
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![moved, moved + 1]);
}
