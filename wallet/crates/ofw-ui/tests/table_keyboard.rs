mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column, Table};
use ofw_ui::{A11yAction, A11yResult, Key, Mods, Role, SortDirection};
use table_support::{key_press, make_app, row_node_at, table_node, table_of, TestModel, VIEWPORT};

const NAVY: u32 = 0xFF10_2F3B;
const ALT_MODS: Mods = Mods {
    alt: true,
    ..Mods::NONE
};

fn sortable_columns() -> Vec<Column> {
    vec![
        Column {
            title: "Date".into(),
            width: 100.0,
            min_width: 48.0,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Label".into(),
            width: 120.0,
            min_width: 48.0,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Amount".into(),
            width: 100.0,
            min_width: 48.0,
            align: Align::Right,
            sortable: true,
        },
    ]
}

#[test]
fn tab_reaches_header_row_first_then_moves_to_body() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sortable_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let mut app = make_app(table, VIEWPORT, 1.0);
    let tbl_id = table_node(&app.a11y_snapshot()).id;

    // First Tab lands on the header row, with header 0 as active_descendant.
    app.handle(key_press(Key::Tab, Mods::NONE));
    let s1 = app.a11y_snapshot();
    s1.validate().expect("header-focused snapshot valid");
    let focus_id = s1.focus.expect("header row focused");
    assert_ne!(focus_id, tbl_id);
    let hdr0 = s1
        .nodes
        .iter()
        .find(|n| n.role == Role::ColumnHeader && n.table_info.and_then(|t| t.col) == Some(0))
        .expect("column header 0");
    assert_eq!(s1.active_descendant, Some(hdr0.id));

    // Active header paints the navy focus mark along its top edge.
    let canvas = app.render();
    assert_eq!(canvas.pixel(20, 0), NAVY);
    assert_eq!(canvas.pixel(20, 1), NAVY);

    // Second Tab lands on the table body.
    app.handle(key_press(Key::Tab, Mods::NONE));
    let s2 = app.a11y_snapshot();
    s2.validate().expect("body-focused snapshot valid");
    assert_eq!(s2.focus, Some(tbl_id));
    assert_eq!(s2.active_descendant, Some(row_node_at(&s2, 0).id));
}

#[test]
fn header_arrows_enter_space_and_option_resize_columns() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sortable_columns(),
        Box::new(TestModel::generated(8, calls, sorts.clone())),
    );
    let mut app = make_app(table, VIEWPORT, 1.0);

    // Tab to header row, Right to column 1, Enter to sort ascending, Space for descending.
    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Right, Mods::NONE));
    let snap = app.a11y_snapshot();
    let hdr1 = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::ColumnHeader && n.table_info.and_then(|t| t.col) == Some(1))
        .expect("column header 1");
    assert_eq!(snap.active_descendant, Some(hdr1.id));

    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(
        table_of(&app).sort_state(),
        Some((1, SortDirection::Ascending))
    );
    app.handle(key_press(Key::Space, Mods::NONE));
    assert_eq!(
        table_of(&app).sort_state(),
        Some((1, SortDirection::Descending))
    );
    assert_eq!(*sorts.borrow(), vec![(1, true), (1, false)]);

    // Option+Right widens column 1 by 16 points, Option+Left narrows by 16 points.
    app.handle(key_press(Key::Right, ALT_MODS));
    assert_eq!(table_of(&app).column_widths()[1], 136.0);
    app.handle(key_press(Key::Left, ALT_MODS));
    assert_eq!(table_of(&app).column_widths()[1], 120.0);

    // Option+Right shrinks later columns toward their minimums and stops at the table edge.
    for _ in 0..30 {
        app.handle(key_press(Key::Right, ALT_MODS));
    }
    assert_eq!(table_of(&app).column_widths(), vec![100.0, 212.0, 48.0]);
}

#[test]
fn header_a11y_increment_and_decrement_resize_column() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sortable_columns(),
        Box::new(TestModel::generated(4, calls, sorts)),
    );
    let mut app = make_app(table, VIEWPORT, 1.0);
    let snap = app.a11y_snapshot();
    let hdr0 = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::ColumnHeader && n.table_info.and_then(|t| t.col) == Some(0))
        .expect("column header 0");
    assert!(hdr0.actions.press);
    assert!(hdr0.actions.increment);
    assert!(hdr0.actions.decrement);
    let hdr0_id = hdr0.id;

    let (inc, _) = app.perform_a11y(hdr0_id, A11yAction::Increment, None);
    assert_eq!(inc, A11yResult::Handled);
    assert_eq!(table_of(&app).column_widths()[0], 116.0);

    let (dec, _) = app.perform_a11y(hdr0_id, A11yAction::Decrement, None);
    assert_eq!(dec, A11yResult::Handled);
    assert_eq!(table_of(&app).column_widths()[0], 100.0);
    app.a11y_snapshot().validate().expect("valid after resize");
}
