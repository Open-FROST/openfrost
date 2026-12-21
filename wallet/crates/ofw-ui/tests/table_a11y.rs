mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yResult, A11yValue, App, Key, Mods, Role, Size, SortDirection, States, Widget,
};
use table_support::{
    click_header, focus_table_body, key_press, make_app, row_node_at, sample_columns, table_node,
    table_of, with_table, TestModel, CMD_MODS, SHIFT_MODS, VIEWPORT,
};

fn generated_app(rows: usize) -> App {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(rows, calls, sorts);
    make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0)
}

#[test]
fn scroll_to_row_publishes_distant_row_and_makes_it_active() {
    let mut app = generated_app(10_000);
    focus_table_body(&mut app);
    let before = app.a11y_snapshot();
    let tid = table_node(&before).id;
    assert!(table_node(&before).actions.scroll_to);
    assert!(before.to_json().contains("\"scroll_to\""));
    assert!(before
        .nodes
        .iter()
        .all(|n| n.table_info.and_then(|t| t.row) != Some(5_000)));

    let res = app
        .perform_a11y(tid, A11yAction::ScrollToRow(5_000), None)
        .0;
    assert_eq!(res, A11yResult::Handled);
    let after = app.a11y_snapshot();
    after.validate().expect("valid after ScrollToRow");
    let row = row_node_at(&after, 5_000);
    assert_eq!(after.active_descendant, Some(row.id));
    assert_eq!(row.children.len(), 3);
    let clip = row.clip.expect("body clip");
    assert!(row.bounds.y >= clip.y && row.bounds.bottom() <= clip.bottom());
    assert_eq!(
        app.perform_a11y(tid, A11yAction::ScrollToRow(10_000), None)
            .0,
        A11yResult::Rejected
    );
}

#[test]
fn row_toggle_selects_multiple_rows_while_select_replaces() {
    let mut app = generated_app(6);
    let snap0 = app.a11y_snapshot();
    let (r0, r2) = (row_node_at(&snap0, 0), row_node_at(&snap0, 2));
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
    assert_eq!(table_of(&app).selected(), vec![0, 2]);
    let both = app.a11y_snapshot();
    assert!(both.node(r0_id).unwrap().states.contains(States::SELECTED));
    assert!(both.node(r2_id).unwrap().states.contains(States::SELECTED));

    let r1_id = row_node_at(&both, 1).id;
    assert_eq!(
        app.perform_a11y(r1_id, A11yAction::Select, None).0,
        A11yResult::Handled
    );
    assert_eq!(table_of(&app).selected(), vec![1]);
}

#[test]
fn row_toggle_a11y_turns_already_selected_row_off() {
    let mut app = generated_app(6);
    let snap0 = app.a11y_snapshot();
    let (r0_id, r2_id) = (row_node_at(&snap0, 0).id, row_node_at(&snap0, 2).id);
    let _ = app.perform_a11y(r0_id, A11yAction::Toggle, None);
    let _ = app.perform_a11y(r2_id, A11yAction::Toggle, None);
    assert_eq!(table_of(&app).selected(), vec![0, 2]);

    // Toggling an already selected row removes it while keeping other selections.
    let res = app.perform_a11y(r0_id, A11yAction::Toggle, None).0;
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(table_of(&app).selected(), vec![2]);
    let after = app.a11y_snapshot();
    assert!(!after.node(r0_id).unwrap().states.contains(States::SELECTED));
    assert!(after.node(r2_id).unwrap().states.contains(States::SELECTED));

    // Toggling the final selected row clears the selection.
    let _ = app.perform_a11y(r2_id, A11yAction::Toggle, None);
    assert!(table_of(&app).selected().is_empty());
    let empty = app.a11y_snapshot();
    assert!(!empty.node(r2_id).unwrap().states.contains(States::SELECTED));
}

#[test]
fn keyboard_cmd_space_toggles_already_selected_row_off() {
    let mut app = generated_app(6);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(table_of(&app).selected(), vec![0, 1]);

    // Cmd+Space on already selected active row 1 removes only row 1.
    app.handle(key_press(Key::Space, CMD_MODS));
    assert_eq!(table_of(&app).selected(), vec![0]);

    // Select row 0 alone, then Cmd+Space toggles row 0 off completely.
    app.handle(key_press(Key::Home, Mods::NONE));
    assert_eq!(table_of(&app).selected(), vec![0]);
    app.handle(key_press(Key::Space, CMD_MODS));
    assert!(table_of(&app).selected().is_empty());
    assert!(table_of(&app).selected_keys().is_empty());
}

#[test]
fn row_has_no_joined_name_and_long_cell_value_reaches_snapshot_whole() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut model = TestModel::generated(3, calls, sorts);
    let long_label = "a".repeat(600);
    model.set_cell(0, 1, long_label.clone());
    let table =
        Table::new(sample_columns(), Box::new(model)).with_name("Transactions\n\u{202E}spoof");
    let mut app = make_app(table, VIEWPORT, 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("valid snapshot");

    let tnode = table_node(&snap);
    assert!(!tnode.name.contains('\n') && !tnode.name.contains('\u{202E}'));
    assert!(tnode.name.contains("Transactions"));
    let r0 = row_node_at(&snap, 0);
    assert!(!r0.name.contains("aaaa") && !r0.name.contains("sats"));
    let cell1 = snap.node(r0.children[1]).expect("cell 1");
    assert_eq!(cell1.value, Some(A11yValue::Text(long_label.into())));
    assert_eq!(cell1.relations.headers.len(), 1);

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
    let model = TestModel::generated(4, calls, sorts);
    let loading = Table::new(sample_columns(), Box::new(model)).status(Some("Loading".into()));
    let mut app = make_app(loading, VIEWPORT, 1.0);
    let _ = app.render();
    let snap = app.a11y_snapshot();
    snap.validate().expect("loading table snapshot valid");
    let status_row = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Row && n.name == "Loading")
        .expect("named Loading status row");
    assert_eq!(status_row.table_info, None);

    let mut empty_app = generated_app(0);
    let _ = empty_app.render();
    let empty_snap = empty_app.a11y_snapshot();
    empty_snap.validate().expect("empty table snapshot valid");
    assert!(empty_snap
        .nodes
        .iter()
        .any(|n| n.role == Role::Row && n.name == "No rows"));
}

#[test]
fn oversized_cell_text_caps_at_64_kib_with_ellipsis() {
    let (oc, os) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut big_model = TestModel::generated(1, oc, os);
    big_model.set_cell(0, 1, "x".repeat(70_000));
    let big_app = make_app(
        Table::new(sample_columns(), Box::new(big_model)),
        VIEWPORT,
        1.0,
    );
    let big_snap = big_app.a11y_snapshot();
    let big_row = row_node_at(&big_snap, 0);
    let Some(A11yValue::Text(text)) = &big_snap.node(big_row.children[1]).unwrap().value else {
        panic!("expected text value on cell");
    };
    assert!(text.len() <= 64 * 1024);
    assert!(text.ends_with('…'));
}

fn row_names(app: &App) -> Vec<String> {
    let snap = app.a11y_snapshot();
    let rows = snap.nodes.iter().filter(|n| n.role == Role::Row);
    rows.map(|n| n.name.to_string()).collect()
}

fn assert_only_header_row(app: &App) {
    app.a11y_snapshot()
        .validate()
        .expect("hidden table snapshot valid");
    assert_eq!(row_names(app), vec!["Column headers"]);
}

#[test]
fn hidden_table_body_publishes_no_rows_and_old_row_ids_do_nothing() {
    let activated = Rc::new(RefCell::new(Vec::new()));
    let sink = activated.clone();
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(20, calls, sorts);
    let table = Table::new(sample_columns(), Box::new(model))
        .on_activate(move |row| sink.borrow_mut().push(row));
    let mut app = make_app(table, VIEWPORT, 1.0);
    let old_row = row_node_at(&app.a11y_snapshot(), 0).id;
    let header_only = Size::new(VIEWPORT.w, table_of(&app).header_height());

    for size in [Size::ZERO, header_only] {
        app.resize(size, 1.0);
        assert_only_header_row(&app);
        let via_app = app.perform_a11y(old_row, A11yAction::Press, None).0;
        let direct = with_table(&mut app, |t| {
            t.perform_a11y(old_row, A11yAction::Press, None)
        });
        assert_eq!(via_app, A11yResult::Unsupported);
        assert_eq!(direct, A11yResult::Unsupported);
        assert!(activated.borrow().is_empty());
    }
}

#[test]
fn hidden_status_and_empty_tables_publish_no_status_row() {
    for (rows, status) in [(20, Some("Loading")), (0, None)] {
        let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
        let model = TestModel::generated(rows, calls, sorts);
        let table = Table::new(sample_columns(), Box::new(model)).status(status.map(String::from));
        let mut app = make_app(table, VIEWPORT, 1.0);
        let shown = status.unwrap_or("No rows");
        assert_eq!(row_names(&app), vec!["Column headers", shown]);

        let header_only = Size::new(VIEWPORT.w, table_of(&app).header_height());
        for size in [Size::ZERO, header_only] {
            app.resize(size, 1.0);
            assert_only_header_row(&app);
        }
    }
}

#[test]
fn table_metadata_and_cells_escape_without_splitting_tokens_at_the_byte_limit() {
    const RAW: &str = "A\u{202E}[";
    const SPOKEN: &str = "A[U+202E RLO][U+005B]";
    let mut columns = sample_columns();
    columns[0].title = RAW.into();
    let mut model = TestModel::generated(1, Rc::default(), Rc::default());
    model.set_cell(0, 0, RAW.into());
    model.set_cell(0, 1, "[".repeat(10_000));
    let table = Table::new(columns, Box::new(model)).with_name(RAW);
    let mut app = make_app(table, VIEWPORT, 1.0);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.nodes.iter().filter(|n| n.name == SPOKEN).count(), 2);
    let row = row_node_at(&snap, 0);
    let cell = |i: usize| snap.node(row.children[i]).unwrap().value.as_ref().unwrap();
    assert!(matches!(cell(0), A11yValue::Text(s) if s.as_str() == SPOKEN));
    let token = "[U+005B]";
    let full = token.repeat((64 * 1024 - '…'.len_utf8()) / token.len());
    assert!(matches!(cell(1), A11yValue::Text(s) if s.as_str() == format!("{full}…")));
    with_table(&mut app, |t| t.set_status(Some(RAW.into())));
    let snap = app.a11y_snapshot();
    assert_eq!(table_node(&snap).description.as_deref(), Some(SPOKEN));
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.role == Role::Row && n.name == SPOKEN));
}

#[test]
fn long_blank_status_keeps_rows_and_column_fallbacks() {
    let mut cols = sample_columns();
    cols[0].title = " ".repeat(161);
    let model = TestModel::generated(1, Rc::default(), Rc::default());
    let table = Table::new(cols, Box::new(model)).status(Some(" ".repeat(161)));
    let app = make_app(table, VIEWPORT, 1.0);
    let snap = app.a11y_snapshot();
    assert_eq!(table_node(&snap).description, None);
    assert!(snap.nodes.iter().any(|n| n.name == "Column 1"));
    assert!(!row_node_at(&snap, 0).children.is_empty());
}
