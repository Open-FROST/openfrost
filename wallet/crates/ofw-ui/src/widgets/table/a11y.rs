//! This module builds the [`Table`] accessibility root node and column header row.

use super::a11y_actions::A11yTarget;
use super::{Table, SET_COLUMN_WIDTH_ACTION};
use crate::access::{
    A11yBuilder, A11yKey, A11yNode, A11yValue, CustomAction, NodeId, Role, SortDirection, States,
    TableInfo,
};
use crate::geometry::Rect;

const HEADER_ROW_NAME: &str = "Column headers";
/// Key kinds that start with this prefix belong to the toolkit, so no application key matches.
const TOOLKIT_KEY_PREFIX: &str = "ofw-ui:";

impl Table {
    pub(super) fn build_table_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let _ = self.reconcile_model();
        self.window_origin.set(builder.origin());
        self.a11y_targets.borrow_mut().clear();
        let root_node = self.table_root_node(builder);
        let mut active_id = None;
        let table_id = builder.with_node(root_node, |b| {
            let header_ids = self.emit_column_headers(b);
            active_id = self.emit_rows(b, &header_ids);
        });
        if let Some(node) = builder.node_mut(table_id) {
            node.relations.active_descendant = active_id;
        }
        Some(table_id)
    }

    fn table_root_node(&self, builder: &A11yBuilder) -> A11yNode {
        let mut node = A11yNode::new(self.id, Role::Table, &self.name, builder.bounds(self.size));
        node.states = States::MULTISELECTABLE;
        if self.body_visible() {
            node.states.insert(States::FOCUSABLE);
        }
        node.actions.scroll_to = self.rows_actionable();
        node.description = self.accessible_status();
        node.table_info = Some(make_table_info(
            self.model.rows(),
            self.columns.len(),
            None,
            None,
            self.sort.map(|(_, dir)| dir),
        ));
        node
    }

    fn emit_column_headers(&self, b: &mut A11yBuilder) -> Vec<NodeId> {
        if self.columns.is_empty() {
            return Vec::new();
        }
        let header_h = self.header_height.min(self.size.h);
        let clip = Rect::new(0.0, 0.0, self.size.w, header_h);
        let mut row = A11yNode::new(
            self.header_row_id,
            Role::Row,
            HEADER_ROW_NAME,
            clip.translate(b.origin()),
        );
        if self.headers_visible() {
            row.states = States::FOCUSABLE;
        }
        let mut ids = Vec::with_capacity(self.columns.len());
        let row_id = b.with_node(row, |b| self.emit_header_cells(b, clip, &mut ids));
        let active_hdr = ids.get(self.active_header.min(ids.len() - 1)).copied();
        if let Some(node) = b.node_mut(row_id) {
            node.relations.active_descendant = active_hdr;
        }
        ids
    }

    fn emit_header_cells(&self, b: &mut A11yBuilder, clip: Rect, ids: &mut Vec<NodeId>) {
        b.with_clip(clip, |b| {
            let mut x = 0.0_f64;
            for (col_idx, col) in self.columns.iter().enumerate() {
                let rect =
                    Rect::new(self.column_x(x), 0.0, col.width, clip.h).translate(b.origin());
                ids.push(self.emit_one_header(b, col_idx, rect));
                x += f64::from(col.width);
            }
        });
    }

    fn emit_one_header(&self, b: &mut A11yBuilder, col_idx: usize, bounds: Rect) -> NodeId {
        let col = &self.columns[col_idx];
        let raw_id = b.id_for_key(self.header_a11y_key(col_idx));
        let title = header_label(&col.title, col_idx);
        let sort_dir = self.sort.and_then(|(sc, d)| (sc == col_idx).then_some(d));
        let mut node = A11yNode::new(raw_id, Role::ColumnHeader, title, bounds);
        let visible = self.headers_visible();
        node.actions.press = visible && col.sortable;
        node.actions.increment = visible;
        node.actions.decrement = visible;
        if visible && self.on_header_width_request.is_some() {
            node.actions.custom.push(CustomAction {
                id: SET_COLUMN_WIDTH_ACTION.to_string(),
                name: "Set column width".into(),
            });
        }
        node.value = col.sortable.then(|| sort_value(sort_dir)).flatten();
        node.table_info = Some(make_table_info(
            self.model.rows(),
            self.columns.len(),
            None,
            Some(col_idx),
            sort_dir,
        ));
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, A11yTarget::Header(col_idx));
        live_id
    }

    // A table built without `with_id` gets a new id each time, so its keys are model keys and
    // the released-record cap covers them.
    fn header_a11y_key(&self, col: usize) -> A11yKey {
        let kind = format!("{TOOLKIT_KEY_PREFIX}table-header");
        A11yKey::model(kind, self.id.raw()).part(format!("col-{col}"))
    }

    pub(super) fn accessible_status(&self) -> Option<crate::A11yText> {
        self.status
            .as_ref()
            .map(|(_, text)| text.clone())
            .or_else(|| self.active_status().map(Into::into))
    }

    pub(super) fn status_a11y_key(&self) -> A11yKey {
        A11yKey::model(format!("{TOOLKIT_KEY_PREFIX}table-status"), self.id.raw())
    }

    pub(super) fn row_a11y_key(&self, row_key: u64) -> A11yKey {
        let kind = format!("{TOOLKIT_KEY_PREFIX}table-{}-row", self.id.raw());
        A11yKey::model(kind, row_key)
    }
}

pub(super) fn make_table_info(
    rows: usize,
    cols: usize,
    row: Option<usize>,
    col: Option<usize>,
    sort: Option<SortDirection>,
) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row,
        col,
        row_span: 1,
        col_span: 1,
        sort,
    }
}

fn header_label(raw: &str, col_idx: usize) -> crate::A11yText {
    let safe = crate::access_escape::a11y_label(raw, "");
    if safe.trim().is_empty() {
        format!("Column {}", col_idx + 1).into()
    } else {
        safe
    }
}

fn sort_value(sort: Option<SortDirection>) -> Option<A11yValue> {
    match sort {
        Some(SortDirection::Ascending) => Some(A11yValue::Text("sort_ascending".into())),
        Some(SortDirection::Descending) => Some(A11yValue::Text("sort_descending".into())),
        None => None,
    }
}
