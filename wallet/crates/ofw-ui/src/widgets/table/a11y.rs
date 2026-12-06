//! This module builds the [`Table`] accessibility subtree with virtualized cells and row proxies.

use std::collections::BTreeSet;
use std::ops::Range;

use ofw_font::display_safe;

use super::a11y_actions::A11yTarget;
use super::paint::MAX_CELL_CHARS;
use super::{Table, EMPTY_TABLE_STATUS};
use crate::access::{
    A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, SetInfo, SortDirection, States,
    TableInfo,
};
use crate::geometry::Rect;

const A11Y_PROXY_MARGIN: usize = 64;
const MAX_SELECTED_PROXIES: usize = 64;

impl Table {
    pub(super) fn build_table_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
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
        node.states = States::FOCUSABLE | States::MULTISELECTABLE;
        if self.model.rows() == 0 {
            node.description = Some(EMPTY_TABLE_STATUS.to_string());
        }
        node.table_info = Some(TableInfo {
            rows: self.model.rows(),
            cols: self.columns.len(),
            row: None,
            col: None,
            row_span: 1,
            col_span: 1,
            sort: None,
        });
        node
    }

    fn emit_column_headers(&self, b: &mut A11yBuilder) -> Vec<NodeId> {
        let header_h = self.header_height.min(self.size.h);
        let header_clip = Rect::new(0.0, 0.0, self.size.w, header_h);
        let mut ids = Vec::with_capacity(self.columns.len());
        b.with_clip(header_clip, |b| {
            let mut x = 0.0_f64;
            for (col_idx, col) in self.columns.iter().enumerate() {
                let rect =
                    Rect::new(self.column_x(x), 0.0, col.width, header_h).translate(b.origin());
                ids.push(self.emit_one_header(b, col_idx, rect));
                x += f64::from(col.width);
            }
        });
        ids
    }

    fn emit_one_header(&self, b: &mut A11yBuilder, col_idx: usize, bounds: Rect) -> NodeId {
        let col = &self.columns[col_idx];
        let raw_id = b.id_for_key(self.header_a11y_key(col_idx));
        let title = header_label(&col.title, col_idx);
        let sort_dir = self.sort.and_then(|(sc, d)| (sc == col_idx).then_some(d));
        let mut node = A11yNode::new(raw_id, Role::ColumnHeader, title, bounds);
        node.actions.press = col.sortable;
        node.value = col.sortable.then(|| sort_value(sort_dir)).flatten();
        node.table_info = Some(TableInfo {
            rows: self.model.rows(),
            cols: self.columns.len(),
            row: None,
            col: Some(col_idx),
            row_span: 1,
            col_span: 1,
            sort: sort_dir,
        });
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, A11yTarget::Header(col_idx));
        live_id
    }

    fn emit_rows(&self, b: &mut A11yBuilder, header_ids: &[NodeId]) -> Option<NodeId> {
        let body_clip = Rect::new(0.0, self.header_height, self.size.w, self.body_height());
        let vis = self.visible_row_range();
        let rows = self.a11y_row_indices(&vis);
        let active_row = self.resolved_active_row();
        let mut seen_keys = BTreeSet::new();
        let mut active_id = None;
        b.with_clip(body_clip, |b| {
            for row in rows {
                let key = self.model.row_key(row);
                // Duplicate keys break the model contract. Keep only the first so ids stay unique.
                if !seen_keys.insert(key) {
                    continue;
                }
                let id = if vis.contains(&row) {
                    self.emit_materialized_row(b, row, key, header_ids)
                } else {
                    self.emit_proxy_row(b, row, key)
                };
                if active_row == Some(row) {
                    active_id = Some(id);
                }
            }
        });
        active_id
    }

    fn emit_materialized_row(
        &self,
        b: &mut A11yBuilder,
        row: usize,
        key: u64,
        header_ids: &[NodeId],
    ) -> NodeId {
        let cells: Vec<String> = (0..self.columns.len())
            .map(|col| display_safe(&self.model.cell(row, col), MAX_CELL_CHARS))
            .collect();
        let row_key = self.row_a11y_key(key);
        let raw_id = b.id_for_key(row_key.clone());
        let row_y = self.row_local_y(row);
        let node = self.base_row_node(b, raw_id, row, key, format_row_name(&cells, row), row_y);
        let live_id = b.with_node(node, |b| {
            self.emit_row_cells(b, row, row_y, &row_key, &cells, header_ids);
        });
        self.record_target(raw_id, live_id, A11yTarget::Row(key));
        live_id
    }

    fn emit_row_cells(
        &self,
        b: &mut A11yBuilder,
        row: usize,
        row_y: f32,
        row_key: &A11yKey,
        cells: &[String],
        header_ids: &[NodeId],
    ) {
        let (total_rows, total_cols) = (self.model.rows(), self.columns.len());
        let mut x = 0.0_f64;
        for (col_idx, (col, text)) in self.columns.iter().zip(cells).enumerate() {
            let cell_id = b.id_for_key(row_key.clone().part(format!("cell-{col_idx}")));
            let bounds = Rect::new(self.column_x(x), row_y, col.width, self.row_height)
                .translate(b.origin());
            let mut cell = A11yNode::new(cell_id, Role::Cell, text.clone(), bounds);
            cell.value = Some(A11yValue::Text(text.clone()));
            cell.clip = Some(bounds);
            cell.relations.headers = vec![header_ids[col_idx]];
            cell.table_info = Some(cell_table_info(total_rows, total_cols, row, col_idx));
            b.add_leaf(cell);
            x += f64::from(col.width);
        }
    }

    fn emit_proxy_row(&self, b: &mut A11yBuilder, row: usize, key: u64) -> NodeId {
        let raw_id = b.id_for_key(self.row_a11y_key(key));
        let row_y = self.row_local_y(row);
        let node = self.base_row_node(b, raw_id, row, key, format!("Row {}", row + 1), row_y);
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, A11yTarget::Row(key));
        live_id
    }

    fn base_row_node(
        &self,
        b: &A11yBuilder,
        id: NodeId,
        row: usize,
        key: u64,
        name: String,
        row_y: f32,
    ) -> A11yNode {
        let total_rows = self.model.rows();
        let bounds = Rect::new(0.0, row_y, self.size.w, self.row_height).translate(b.origin());
        let mut node = A11yNode::new(id, Role::Row, name, bounds);
        node.states
            .set(States::SELECTED, self.selected.contains(&key));
        node.actions.select = true;
        node.actions.scroll_to = true;
        node.actions.press = self.on_activate.is_some();
        node.actions.show_menu = self.on_context_menu.is_some();
        node.set_info = Some(SetInfo {
            position: row + 1,
            size: total_rows,
        });
        node.table_info = Some(row_table_info(total_rows, self.columns.len(), row));
        node
    }

    fn a11y_row_indices(&self, vis: &Range<usize>) -> Vec<usize> {
        let total = self.model.rows();
        if total == 0 {
            return Vec::new();
        }
        let start = vis.start.saturating_sub(A11Y_PROXY_MARGIN);
        let end = vis.end.saturating_add(A11Y_PROXY_MARGIN).min(total);
        let mut set: BTreeSet<usize> = (start..end).collect();
        if let Some(active) = self.resolved_active_row() {
            set.insert(active);
        }
        let mut added = 0;
        for &key in &self.selected {
            if added >= MAX_SELECTED_PROXIES {
                break;
            }
            if let Some(row) = self.model.row_for_key(key).filter(|&r| r < total) {
                set.insert(row);
                added += 1;
            }
        }
        set.into_iter().collect()
    }

    fn header_a11y_key(&self, col: usize) -> A11yKey {
        A11yKey::widget(format!("table-{}-header-{col}", self.id.raw()))
    }

    fn row_a11y_key(&self, row_key: u64) -> A11yKey {
        A11yKey::model(format!("table-{}-row", self.id.raw()), row_key)
    }
}

fn header_label(raw: &str, col_idx: usize) -> String {
    let safe = display_safe(raw, MAX_CELL_CHARS);
    if safe.trim().is_empty() {
        format!("Column {}", col_idx + 1)
    } else {
        safe
    }
}

fn row_table_info(rows: usize, cols: usize, row: usize) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row: Some(row),
        col: None,
        row_span: 1,
        col_span: 1,
        sort: None,
    }
}

fn cell_table_info(rows: usize, cols: usize, row: usize, col: usize) -> TableInfo {
    TableInfo {
        rows,
        cols,
        row: Some(row),
        col: Some(col),
        row_span: 1,
        col_span: 1,
        sort: None,
    }
}

fn sort_value(sort: Option<SortDirection>) -> Option<A11yValue> {
    match sort {
        Some(SortDirection::Ascending) => Some(A11yValue::Text("sort_ascending".to_string())),
        Some(SortDirection::Descending) => Some(A11yValue::Text("sort_descending".to_string())),
        None => None,
    }
}

fn format_row_name(cells: &[String], row: usize) -> String {
    let non_empty: Vec<&str> = cells
        .iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        format!("Row {}", row + 1)
    } else {
        non_empty.join(", ")
    }
}
