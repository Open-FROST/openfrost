//! This module builds the virtualized data row, status row and cell accessibility nodes for [`Table`].

use std::collections::BTreeSet;
use std::ops::Range;

use ofw_font::display_safe;

use super::a11y::make_table_info;
use super::a11y_actions::A11yTarget;
use super::{Table, MAX_A11Y_NAME_CHARS};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, SetInfo, States};
use crate::geometry::Rect;

const A11Y_PROXY_MARGIN: usize = 64;
const MAX_SELECTED_PROXIES: usize = 64;
/// This limit matches the 64 KiB imported label limit in the wallet accessibility design.
const MAX_A11Y_CELL_BYTES: usize = 64 * 1024;
const ELLIPSIS: char = '…';

impl Table {
    pub(super) fn emit_rows(&self, b: &mut A11yBuilder, header_ids: &[NodeId]) -> Option<NodeId> {
        let body_clip = Rect::new(0.0, self.header_height, self.size.w, self.body_height());
        if let Some(status) = self.active_status() {
            b.with_clip(body_clip, |b| self.emit_status_row(b, status));
            return None;
        }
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

    fn emit_status_row(&self, b: &mut A11yBuilder, status: &str) {
        let raw_id = b.id_for_key(self.status_a11y_key());
        let row_h = self.row_height.min(self.body_height());
        let bounds = Rect::new(0.0, self.header_height, self.size.w, row_h).translate(b.origin());
        let safe = display_safe(status, MAX_A11Y_NAME_CHARS);
        let mut node = A11yNode::new(raw_id, Role::Row, safe.clone(), bounds);
        node.value = Some(A11yValue::Text(safe));
        b.add_leaf(node);
    }

    fn emit_materialized_row(
        &self,
        b: &mut A11yBuilder,
        row: usize,
        key: u64,
        header_ids: &[NodeId],
    ) -> NodeId {
        let cells: Vec<String> = (0..self.columns.len())
            .map(|col| safe_a11y_cell_text(&self.model.cell(row, col)))
            .collect();
        let row_key = self.row_a11y_key(key);
        let raw_id = b.id_for_key(row_key.clone());
        let row_y = self.row_local_y(row);
        // Never join cell text into a row name because a hostile label could spoof another column.
        let node = self.base_row_node(b, raw_id, row, key, row_y);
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
            let mut cell = A11yNode::new(cell_id, Role::Cell, String::new(), bounds);
            cell.value = Some(A11yValue::Text(text.clone()));
            cell.clip = Some(bounds);
            cell.relations.headers = vec![header_ids[col_idx]];
            cell.table_info = Some(make_table_info(
                total_rows,
                total_cols,
                Some(row),
                Some(col_idx),
                None,
            ));
            b.add_leaf(cell);
            x += f64::from(col.width);
        }
    }

    fn emit_proxy_row(&self, b: &mut A11yBuilder, row: usize, key: u64) -> NodeId {
        let raw_id = b.id_for_key(self.row_a11y_key(key));
        let row_y = self.row_local_y(row);
        let node = self.base_row_node(b, raw_id, row, key, row_y);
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
        row_y: f32,
    ) -> A11yNode {
        let total_rows = self.model.rows();
        let bounds = Rect::new(0.0, row_y, self.size.w, self.row_height).translate(b.origin());
        let mut node = A11yNode::new(id, Role::Row, format!("Row {}", row + 1), bounds);
        node.states
            .set(States::SELECTED, self.selected.contains(&key));
        node.actions.select = true;
        node.actions.toggle = true;
        node.actions.scroll_to = true;
        node.actions.press = self.on_activate.is_some();
        node.actions.show_menu = self.on_context_menu.is_some();
        node.set_info = Some(SetInfo {
            position: row + 1,
            size: total_rows,
        });
        node.table_info = Some(make_table_info(
            total_rows,
            self.columns.len(),
            Some(row),
            None,
            None,
        ));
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

    fn row_a11y_key(&self, row_key: u64) -> A11yKey {
        A11yKey::model(format!("table-{}-row", self.id.raw()), row_key)
    }

    fn status_a11y_key(&self) -> A11yKey {
        A11yKey::widget(format!("table-{}-status", self.id.raw()))
    }
}

fn safe_a11y_cell_text(raw: &str) -> String {
    let mut safe = display_safe(raw, MAX_A11Y_CELL_BYTES);
    if safe.len() <= MAX_A11Y_CELL_BYTES {
        return safe;
    }
    let limit = MAX_A11Y_CELL_BYTES - ELLIPSIS.len_utf8();
    let mut end = limit;
    while end > 0 && !safe.is_char_boundary(end) {
        end -= 1;
    }
    safe.truncate(end);
    safe.push(ELLIPSIS);
    safe
}
