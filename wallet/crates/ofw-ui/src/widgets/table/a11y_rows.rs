//! This module builds the virtualized data row, status row and cell accessibility nodes for [`Table`].

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use ofw_font::display_safe;

use super::a11y::make_table_info;
use super::a11y_actions::A11yTarget;
use super::paint::MAX_CELL_CHARS;
use super::{Table, MAX_A11Y_NAME_CHARS};
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, NodeId, Role, SetInfo, States};
use crate::geometry::Rect;

const A11Y_PROXY_MARGIN: usize = 64;
/// This limit matches the 64 KiB imported label limit in the wallet accessibility design.
const MAX_A11Y_CELL_BYTES: usize = 64 * 1024;
const ELLIPSIS: char = '…';

type CellCacheMap = BTreeMap<(usize, u64, usize, bool), String>;

pub(super) struct A11yCellCache {
    revision: u64,
    values: CellCacheMap,
}

impl A11yCellCache {
    pub(super) fn new(revision: u64) -> A11yCellCache {
        A11yCellCache {
            revision,
            values: BTreeMap::new(),
        }
    }

    fn take_for(&mut self, revision: u64) -> CellCacheMap {
        if self.revision == revision {
            std::mem::take(&mut self.values)
        } else {
            self.revision = revision;
            self.values.clear();
            BTreeMap::new()
        }
    }

    fn store(&mut self, revision: u64, values: CellCacheMap) {
        self.revision = revision;
        self.values = values;
    }
}

struct RowEmitCx<'a> {
    vis: &'a Range<usize>,
    active_row: Option<usize>,
    header_ids: &'a [NodeId],
    prev: CellCacheMap,
    next: CellCacheMap,
}

impl Table {
    pub(super) fn emit_rows(&self, b: &mut A11yBuilder, header_ids: &[NodeId]) -> Option<NodeId> {
        let rev = self.model.revision();
        // Focus and painting skip a hidden body, so no row or row action reaches a screen reader.
        if !self.body_visible() {
            self.a11y_cells.borrow_mut().store(rev, BTreeMap::new());
            return None;
        }
        let body_clip = Rect::new(0.0, self.header_height, self.size.w, self.body_height());
        if let Some(status) = self.active_status() {
            self.a11y_cells.borrow_mut().store(rev, BTreeMap::new());
            b.with_clip(body_clip, |b| self.emit_status_row(b, status));
            return None;
        }
        let vis = self.visible_row_range();
        let mut emit = RowEmitCx {
            vis: &vis,
            active_row: self.resolved_active_row(),
            header_ids,
            prev: self.a11y_cells.borrow_mut().take_for(rev),
            next: BTreeMap::new(),
        };
        let mut active_id = None;
        b.with_clip(body_clip, |b| active_id = self.emit_data_rows(b, &mut emit));
        self.a11y_cells.borrow_mut().store(rev, emit.next);
        active_id
    }

    fn emit_data_rows(&self, b: &mut A11yBuilder, emit: &mut RowEmitCx<'_>) -> Option<NodeId> {
        let mut active_id = None;
        for (row, key) in self.select_published_rows(emit) {
            let id = if emit.vis.contains(&row) || emit.active_row == Some(row) {
                self.emit_materialized_row(b, row, key, true, emit)
            } else if self.is_row_selected(row) {
                self.emit_materialized_row(b, row, key, false, emit)
            } else {
                self.emit_proxy_row(b, row, key)
            };
            if emit.active_row == Some(row) {
                active_id = Some(id);
            }
        }
        active_id
    }

    fn select_published_rows(&self, emit: &RowEmitCx<'_>) -> Vec<(usize, u64)> {
        let proxies: BTreeSet<usize> = self.selected_proxies().into_iter().collect();
        let mut best_by_key: BTreeMap<u64, (u8, usize)> = BTreeMap::new();
        for row in self.a11y_row_indices(emit.vis, &proxies) {
            let key = self.model.row_key(row);
            let rank = row_publish_priority(row, emit, &proxies);
            // Duplicate keys break the model contract. Keep the highest-priority row per key.
            if best_by_key.get(&key).is_none_or(|&(best, _)| best > rank) {
                best_by_key.insert(key, (rank, row));
            }
        }
        let mut chosen: Vec<(usize, u64)> = best_by_key
            .into_iter()
            .map(|(key, (_, row))| (row, key))
            .collect();
        chosen.sort_unstable_by_key(|&(row, _)| row);
        chosen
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
        full: bool,
        emit: &mut RowEmitCx<'_>,
    ) -> NodeId {
        let cells: Vec<String> = (0..self.columns.len())
            .map(|col| self.cached_cell_text(emit, row, key, col, full))
            .collect();
        let row_key = self.row_a11y_key(key);
        let raw_id = b.id_for_key(row_key.clone());
        let row_y = self.row_local_y(row);
        // Never join cell text into a row name because a hostile label could spoof another column.
        let node = self.base_row_node(b, raw_id, row, row_y);
        let live_id = b.with_node(node, |b| {
            self.emit_row_cells(b, row, row_y, &row_key, cells, emit.header_ids);
        });
        self.record_target(raw_id, live_id, A11yTarget::Row { row, key });
        live_id
    }

    fn cached_cell_text(
        &self,
        emit: &mut RowEmitCx<'_>,
        row: usize,
        key: u64,
        col: usize,
        full: bool,
    ) -> String {
        let cache_key = (row, key, col, full);
        if let Some(text) = emit.prev.remove(&cache_key) {
            emit.next.insert(cache_key, text.clone());
            return text;
        }
        if let Some(text) = emit.next.get(&cache_key) {
            return text.clone();
        }
        let raw = self.model.cell(row, col);
        let safe = if full {
            safe_a11y_cell_text(&raw)
        } else {
            let mut text = display_safe(&raw, MAX_CELL_CHARS);
            text.shrink_to_fit();
            text
        };
        emit.next.insert(cache_key, safe.clone());
        safe
    }

    fn emit_row_cells(
        &self,
        b: &mut A11yBuilder,
        row: usize,
        row_y: f32,
        row_key: &A11yKey,
        cells: Vec<String>,
        header_ids: &[NodeId],
    ) {
        let (rows, cols) = (self.model.rows(), self.columns.len());
        let mut x = 0.0_f64;
        for (col_idx, (col, text)) in self.columns.iter().zip(cells).enumerate() {
            let cell_id = b.id_for_key(row_key.clone().part(format!("cell-{col_idx}")));
            let bounds = Rect::new(self.column_x(x), row_y, col.width, self.row_height)
                .translate(b.origin());
            let mut cell = A11yNode::new(cell_id, Role::Cell, String::new(), bounds);
            cell.value = Some(A11yValue::Text(text));
            cell.clip = Some(bounds);
            cell.relations.headers = vec![header_ids[col_idx]];
            cell.table_info = Some(make_table_info(rows, cols, Some(row), Some(col_idx), None));
            b.add_leaf(cell);
            x += f64::from(col.width);
        }
    }

    fn emit_proxy_row(&self, b: &mut A11yBuilder, row: usize, key: u64) -> NodeId {
        let raw_id = b.id_for_key(self.row_a11y_key(key));
        let row_y = self.row_local_y(row);
        let node = self.base_row_node(b, raw_id, row, row_y);
        let live_id = b.add_leaf(node);
        self.record_target(raw_id, live_id, A11yTarget::Row { row, key });
        live_id
    }

    fn base_row_node(&self, b: &A11yBuilder, id: NodeId, row: usize, row_y: f32) -> A11yNode {
        let total = self.model.rows();
        let bounds = Rect::new(0.0, row_y, self.size.w, self.row_height).translate(b.origin());
        let mut node = A11yNode::new(id, Role::Row, format!("Row {}", row + 1), bounds);
        node.states.set(States::SELECTED, self.is_row_selected(row));
        node.actions.select = true;
        node.actions.toggle = true;
        node.actions.scroll_to = true;
        node.actions.press = self.on_activate.is_some();
        node.actions.show_menu = self.on_context_menu.is_some();
        node.set_info = Some(SetInfo {
            position: row + 1,
            size: total,
        });
        let info = make_table_info(total, self.columns.len(), Some(row), None, None);
        node.table_info = Some(info);
        node
    }

    fn a11y_row_indices(&self, vis: &Range<usize>, proxies: &BTreeSet<usize>) -> Vec<usize> {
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
        set.extend(proxies.iter().copied().filter(|&row| row < total));
        set.into_iter().collect()
    }

    fn row_a11y_key(&self, row_key: u64) -> A11yKey {
        A11yKey::model(format!("table-{}-row", self.id.raw()), row_key)
    }
}

fn row_publish_priority(row: usize, emit: &RowEmitCx<'_>, proxies: &BTreeSet<usize>) -> u8 {
    if emit.active_row == Some(row) {
        0
    } else if emit.vis.contains(&row) {
        1
    } else if proxies.contains(&row) {
        2
    } else {
        3
    }
}

fn safe_a11y_cell_text(raw: &str) -> String {
    let clipped = raw.len() > MAX_A11Y_CELL_BYTES;
    let head = &raw[..floor_char_boundary(raw, MAX_A11Y_CELL_BYTES)];
    let mut safe = display_safe(head, MAX_A11Y_CELL_BYTES);
    if safe.len() > MAX_A11Y_CELL_BYTES || clipped {
        let max_prefix = MAX_A11Y_CELL_BYTES - ELLIPSIS.len_utf8();
        if safe.len() > max_prefix {
            safe.truncate(floor_char_boundary(&safe, max_prefix));
        }
        safe.push(ELLIPSIS);
    }
    safe.shrink_to_fit();
    safe
}

fn floor_char_boundary(text: &str, limit: usize) -> usize {
    let mut end = limit.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

#[cfg(test)]
#[path = "a11y_rows_tests.rs"]
mod tests;
