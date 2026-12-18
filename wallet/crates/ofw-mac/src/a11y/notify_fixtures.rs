//! Snapshot fixtures for the notification unit tests. Each fixture passes the checks the toolkit
//! runs on a published snapshot, so a test never pins behaviour on a tree no app could publish.

use ofw_ui::{A11yNode, A11ySnapshot, A11yValue, NodeId, Rect, Role, States, TableInfo};

/// `snap_with` links each child back to its parent and builds a checked snapshot.
pub(super) fn snap_with(
    root: NodeId,
    mut nodes: Vec<A11yNode>,
    focus: Option<NodeId>,
) -> A11ySnapshot {
    let links: Vec<(NodeId, NodeId)> = nodes
        .iter()
        .flat_map(|n| n.children.iter().map(move |&child| (child, n.id)))
        .collect();
    for (child, parent) in links {
        if let Some(node) = nodes.iter_mut().find(|n| n.id == child) {
            node.parent = Some(parent);
        }
    }
    let snap = A11ySnapshot {
        revision: 1,
        root,
        nodes,
        focus,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    };
    assert_valid(&snap);
    snap
}

/// `assert_valid` fails the test when `snap` breaks a published-snapshot invariant.
pub(super) fn assert_valid(snap: &A11ySnapshot) {
    if let Err(err) = snap.validate() {
        panic!("invalid fixture: {err}");
    }
}

pub(super) fn node_with(id: NodeId, role: Role, name: &str, children: Vec<NodeId>) -> A11yNode {
    let mut n = A11yNode::new(id, role, name, Rect::new(0.0, 0.0, 100.0, 20.0));
    n.children = children;
    n
}

/// `field_snapshot` publishes a window holding one text field whose value is `value`.
pub(super) fn field_snapshot(root: NodeId, field: NodeId, value: &str) -> A11ySnapshot {
    let mut field_n = node_with(field, Role::TextField, "F", vec![]);
    field_n.value = Some(A11yValue::Text(value.into()));
    let root_n = node_with(root, Role::Window, "W", vec![field]);
    snap_with(root, vec![root_n, field_n], None)
}

/// `numeric_snapshot` holds a window with one `role` node carrying `value` and no text.
pub(super) fn numeric_snapshot(
    root: NodeId,
    id: NodeId,
    role: Role,
    value: Option<A11yValue>,
) -> A11ySnapshot {
    let mut node = node_with(id, role, "N", vec![]);
    node.value = value;
    let root_n = node_with(root, Role::Window, "W", vec![id]);
    let snap = snap_with(root, vec![root_n, node], None);
    assert_valid(&snap);
    snap
}

/// `progress` is a 0-to-1 range reading `value`, described by `description`.
pub(super) fn progress(value: Option<f64>, description: &str) -> Option<A11yValue> {
    range(value, (0.0, 1.0), description)
}

/// `range` is a range from `limits.0` to `limits.1` reading `value`, described by `description`.
pub(super) fn range(
    value: Option<f64>,
    limits: (f64, f64),
    description: &str,
) -> Option<A11yValue> {
    Some(A11yValue::Range {
        value,
        min: limits.0,
        max: limits.1,
        step: 0.0,
        text: description.into(),
    })
}

/// `focused` marks `node` as the focusable node that holds focus.
pub(super) fn focused(mut node: A11yNode) -> A11yNode {
    node.states.insert(States::FOCUSABLE | States::FOCUSED);
    node
}

/// `table_part` gives one-by-one table metadata at `row` and `col` in a `rows` by `cols` table.
pub(super) fn table_part(
    rows: usize,
    cols: usize,
    row: Option<usize>,
    col: Option<usize>,
) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row,
        col,
        row_span: 1,
        col_span: 1,
        sort: None,
    }
}

/// `pair_snapshot` publishes a focused secure field and a plain field in one window.
pub(super) fn pair_snapshot(sec: NodeId, plain: NodeId) -> A11ySnapshot {
    let root = NodeId::next();
    let mut plain_n = node_with(plain, Role::TextField, "Addr", vec![]);
    plain_n.states = States::FOCUSABLE;
    let nodes = vec![
        node_with(root, Role::Window, "W", vec![sec, plain]),
        focused(node_with(sec, Role::SecureTextField, "Pw", vec![])),
        plain_n,
    ];
    snap_with(root, nodes, Some(sec))
}

/// `TableFixture` names the nodes of [`list_and_table_snapshot`].
pub(super) struct TableFixture {
    pub(super) snap: A11ySnapshot,
    pub(super) list: NodeId,
    pub(super) item: NodeId,
    pub(super) tbl: NodeId,
    pub(super) row: NodeId,
    pub(super) cell: NodeId,
}

/// `list_and_table_snapshot` publishes a one-item list and a ten-row table whose first row is live.
pub(super) fn list_and_table_snapshot() -> TableFixture {
    let [r, list, item, tbl, row, cell] = [(); 6].map(|()| NodeId::next());
    let mut tbl_n = node_with(tbl, Role::Table, "T", vec![row]);
    tbl_n.table_info = Some(table_part(10, 1, None, None));
    let mut row_n = node_with(row, Role::Row, "R1", vec![cell]);
    row_n.table_info = Some(table_part(10, 1, Some(0), None));
    let mut cell_n = node_with(cell, Role::Cell, "C", vec![]);
    cell_n.table_info = Some(table_part(10, 1, Some(0), Some(0)));
    let nodes = vec![
        node_with(r, Role::Window, "W", vec![list, tbl]),
        node_with(list, Role::List, "L", vec![item]),
        node_with(item, Role::ListItem, "I", vec![]),
        tbl_n,
        row_n,
        cell_n,
    ];
    let snap = snap_with(r, nodes, None);
    TableFixture {
        snap,
        list,
        item,
        tbl,
        row,
        cell,
    }
}
