mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{A11yAction, A11yResult, A11yValue, Role, SortDirection, States};
use table_support::{
    click_header, focus_table_body, make_app, row_node_at, sample_columns, table_node, TestModel,
    VIEWPORT,
};

#[test]
fn scroll_to_row_publishes_distant_row_and_makes_it_active() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(10_000, calls, sorts)),
    );
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);

    let before = app.a11y_snapshot();
    let tid = table_node(&before).id;
    assert!(table_node(&before).actions.scroll_to);
    assert!(before.to_json().contains("\"scroll_to\""));
    assert!(before
        .nodes
        .iter()
        .all(|n| n.table_info.and_then(|t| t.row) != Some(5_000)));

    let (res, _) = app.perform_a11y(tid, A11yAction::ScrollToRow(5_000), None);
    assert_eq!(res, A11yResult::Handled);

    let after = app.a11y_snapshot();
    after.validate().expect("valid after ScrollToRow");
    let row = row_node_at(&after, 5_000);
    assert_eq!(after.active_descendant, Some(row.id));
    assert_eq!(row.children.len(), 3);
    let clip = row.clip.expect("body clip");
    assert!(row.bounds.y >= clip.y && row.bounds.bottom() <= clip.bottom());

    // Out-of-range row requests are rejected.
    let (oob, _) = app.perform_a11y(tid, A11yAction::ScrollToRow(10_000), None);
    assert_eq!(oob, A11yResult::Rejected);
}

#[test]
fn row_toggle_selects_multiple_rows_while_select_replaces() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(6, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    let snap0 = app.a11y_snapshot();
    let r0 = row_node_at(&snap0, 0);
    let r2 = row_node_at(&snap0, 2);
    assert!(r0.actions.toggle && r0.actions.select);
    let (r0_id, r2_id) = (r0.id, r2.id);

    assert_eq!(
        app.perform_a11y(r0_id, A11yAction::Toggle, None).0,
        A11yResult::Handled
    );
    assert_eq!(
        app.perform_a11y(r2_id, A11yAction::Toggle, None).0,
        A11yResult::Handled
    );
    assert_eq!(tbl.borrow().selected(), vec![0, 2]);
    let both = app.a11y_snapshot();
    assert!(both.node(r0_id).unwrap().states.contains(States::SELECTED));
    assert!(both.node(r2_id).unwrap().states.contains(States::SELECTED));

    // Select replaces the multi-row selection with a single row.
    let r1_id = row_node_at(&both, 1).id;
    assert_eq!(
        app.perform_a11y(r1_id, A11yAction::Select, None).0,
        A11yResult::Handled
    );
    assert_eq!(tbl.borrow().selected(), vec![1]);
}

#[test]
fn row_has_no_joined_name_and_long_cell_value_reaches_snapshot_whole() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut model = TestModel::generated(3, calls, sorts);
    let long_label = "a".repeat(600);
    model.set_cell(0, 1, long_label.clone());
    let table =
        Table::new(sample_columns(), Box::new(model)).with_name("Transactions\n\u{202E}spoof");
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);

    let snap = app.a11y_snapshot();
    snap.validate().expect("valid snapshot");

    // Table name is sanitized through display_safe.
    let tnode = table_node(&snap);
    assert!(!tnode.name.contains('\n'));
    assert!(!tnode.name.contains('\u{202E}'));
    assert!(tnode.name.contains("Transactions"));

    // Row 0 carries no cell-joined name, while cell 1 carries the full 600-char value.
    let r0 = row_node_at(&snap, 0);
    assert!(!r0.name.contains("aaaa"));
    assert!(!r0.name.contains("sats"));
    let cell1 = snap.node(r0.children[1]).expect("cell 1");
    assert_eq!(cell1.value, Some(A11yValue::Text(long_label)));
    assert_eq!(cell1.relations.headers.len(), 1);

    // TableInfo.sort on the table node tracks the active sort direction.
    assert_eq!(tnode.table_info.unwrap().sort, None);
    click_header(&mut app, 40.0);
    let sorted = app.a11y_snapshot();
    assert_eq!(
        table_node(&sorted).table_info.unwrap().sort,
        Some(SortDirection::Ascending)
    );
    assert!(sorted.to_json().contains("\"sort\": \"ascending\""));
}

#[test]
fn status_loading_and_empty_table_publish_named_status_row() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let loading = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(4, calls, sorts)),
    )
    .status(Some("Loading".to_string()));
    let (mut app, _) = make_app(loading, VIEWPORT, 1.0);
    let _ = app.render();

    let snap = app.a11y_snapshot();
    snap.validate().expect("loading table snapshot valid");
    let status_row = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Row && n.name == "Loading")
        .expect("named Loading status row");
    assert_eq!(status_row.table_info, None);

    // An empty table with no explicit status shows a named "No rows" status row.
    let (ec, es) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let empty = Table::new(sample_columns(), Box::new(TestModel::generated(0, ec, es)));
    let (mut empty_app, _) = make_app(empty, VIEWPORT, 1.0);
    let _ = empty_app.render();
    let empty_snap = empty_app.a11y_snapshot();
    empty_snap.validate().expect("empty table snapshot valid");
    assert!(empty_snap
        .nodes
        .iter()
        .any(|n| n.role == Role::Row && n.name == "No rows"));

    // Oversized cell text is bounded to the 64 KiB label limit.
    let (oc, os) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut big_model = TestModel::generated(1, oc, os);
    big_model.set_cell(0, 1, "x".repeat(70_000));
    let big_table = Table::new(sample_columns(), Box::new(big_model));
    let (big_app, _) = make_app(big_table, VIEWPORT, 1.0);
    let big_snap = big_app.a11y_snapshot();
    let big_row = row_node_at(&big_snap, 0);
    let Some(A11yValue::Text(text)) = &big_snap.node(big_row.children[1]).unwrap().value else {
        panic!("expected text value on cell");
    };
    assert!(text.len() <= 64 * 1024);
    assert!(text.ends_with('…'));
}
