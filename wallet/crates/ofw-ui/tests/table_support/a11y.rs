//! Accessibility query and assertion helpers for `tests/table.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yEvent, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, NodeId, Point, Role,
    SetInfo, SortDirection, States, TableInfo,
};

pub fn table_node(snap: &A11ySnapshot) -> &A11yNode {
    snap.nodes
        .iter()
        .find(|n| n.role == Role::Table)
        .expect("table node present")
}

pub fn header_nodes(snap: &A11ySnapshot) -> Vec<&A11yNode> {
    snap.nodes
        .iter()
        .filter(|n| n.role == Role::ColumnHeader)
        .collect()
}

pub fn row_node_at(snap: &A11ySnapshot, row: usize) -> &A11yNode {
    snap.nodes
        .iter()
        .find(|n| n.role == Role::Row && n.table_info.and_then(|t| t.row) == Some(row))
        .unwrap_or_else(|| panic!("missing row {row}"))
}

pub fn assert_headers_and_cells(snap: &A11ySnapshot, rows: usize, cols: usize) {
    let tnode = table_node(snap);
    assert!(tnode
        .states
        .contains(States::MULTISELECTABLE | States::FOCUSABLE));
    assert_eq!(
        (
            tnode.table_info.unwrap().rows,
            tnode.table_info.unwrap().cols
        ),
        (rows, cols)
    );
    let headers = header_nodes(snap);
    assert_header_sort_states(snap, rows, cols, None);
    assert_row_zero_cells(snap, rows, cols, &headers);
}

pub fn assert_header_sort_states(
    snap: &A11ySnapshot,
    rows: usize,
    cols: usize,
    expected_sort: Option<(usize, SortDirection)>,
) {
    let headers = header_nodes(snap);
    assert_eq!(headers.len(), cols);
    for (col, hdr) in headers.iter().enumerate() {
        let col_sort = expected_sort.and_then(|(sc, dir)| (sc == col).then_some(dir));
        assert_eq!(
            hdr.table_info,
            Some(TableInfo {
                rows,
                cols,
                row: None,
                col: Some(col),
                row_span: 1,
                col_span: 1,
                sort: col_sort,
            })
        );
        let expected_value = match col_sort {
            Some(SortDirection::Ascending) => Some(A11yValue::Text("sort_ascending".to_string())),
            Some(SortDirection::Descending) => Some(A11yValue::Text("sort_descending".to_string())),
            None => None,
        };
        assert_eq!(hdr.value, expected_value);
    }
}

fn assert_row_zero_cells(snap: &A11ySnapshot, rows: usize, cols: usize, headers: &[&A11yNode]) {
    let r0 = row_node_at(snap, 0);
    assert_eq!(
        r0.set_info,
        Some(SetInfo {
            position: 1,
            size: rows
        })
    );
    assert_eq!(r0.children.len(), cols);
    for (col, &cell_id) in r0.children.iter().enumerate() {
        let cell = snap.node(cell_id).expect("cell node");
        assert_eq!(cell.role, Role::Cell);
        assert_eq!(cell.relations.headers, vec![headers[col].id]);
        let ti = cell.table_info.expect("cell table info");
        assert_eq!(
            (ti.row, ti.col, ti.row_span, ti.col_span),
            (Some(0), Some(col), 1, 1)
        );
    }
}

pub fn release_pending_destroyed(app: &mut App) {
    let ids: Vec<NodeId> = app
        .take_a11y_events()
        .into_iter()
        .filter_map(|ev| match ev {
            A11yEvent::Destroyed(id) => Some(id),
            _ => None,
        })
        .collect();
    app.release_destroyed_a11y(&ids);
}

pub fn assert_sort_and_selection_a11y(app: &mut App, tbl: &Rc<RefCell<Table>>) {
    let hdr0 = header_nodes(&app.a11y_snapshot())[0].id;
    let row0_key = tbl.borrow().model().row_key(0);
    let row0_id = row_node_at(&app.a11y_snapshot(), 0).id;

    let (sel_res, _) = app.perform_a11y(row0_id, A11yAction::Select, None);
    assert_eq!(sel_res, A11yResult::Handled);
    assert!(has_selected_state(&app.a11y_snapshot(), row0_id));

    let (asc_res, _) = app.perform_a11y(hdr0, A11yAction::Press, None);
    assert_eq!(asc_res, A11yResult::Handled);
    assert_post_sort_identity(app, tbl, hdr0, row0_key, row0_id);

    let (desc_res, _) = app.perform_a11y(hdr0, A11yAction::Press, None);
    assert_eq!(desc_res, A11yResult::Handled);
    let s_desc = app.a11y_snapshot();
    assert_header_sort_states(
        &s_desc,
        tbl.borrow().model().rows(),
        3,
        Some((0, SortDirection::Descending)),
    );
}

fn has_selected_state(snap: &A11ySnapshot, id: NodeId) -> bool {
    snap.node(id).unwrap().states.contains(States::SELECTED)
}

fn assert_post_sort_identity(
    app: &App,
    tbl: &Rc<RefCell<Table>>,
    hdr0: NodeId,
    row0_key: u64,
    row0_id: NodeId,
) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("valid after ascending sort");
    assert_header_sort_states(
        &snap,
        tbl.borrow().model().rows(),
        3,
        Some((0, SortDirection::Ascending)),
    );
    assert_eq!(
        snap.node(hdr0).unwrap().table_info.unwrap().sort,
        Some(SortDirection::Ascending)
    );
    let moved_idx = (0..tbl.borrow().model().rows())
        .find(|&r| tbl.borrow().model().row_key(r) == row0_key)
        .unwrap();
    assert_eq!(row_node_at(&snap, moved_idx).id, row0_id);
    assert!(snap
        .node(row0_id)
        .unwrap()
        .states
        .contains(States::SELECTED));
}

pub fn assert_row_a11y_callbacks(
    app: &mut App,
    activated: &Rc<RefCell<Vec<usize>>>,
    menus: &Rc<RefCell<Vec<(usize, Point)>>>,
) {
    let r0 = row_node_at(&app.a11y_snapshot(), 0).id;
    assert_eq!(
        app.perform_a11y(r0, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(
        app.perform_a11y(r0, A11yAction::ShowMenu, None).0,
        A11yResult::Handled
    );
    assert_eq!(activated.borrow().last().copied(), Some(0));
    assert_eq!(menus.borrow().last().map(|x| x.0), Some(0));
}
