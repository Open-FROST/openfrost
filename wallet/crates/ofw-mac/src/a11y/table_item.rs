//! This module implements table row, header and cell lookups and item `NSAccessibility` selectors.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yNode, A11ySnapshot, NodeId, Role, SortDirection, States};

use crate::a11y::runtime::{add_methods, with_live_node};
use crate::a11y::tree::{is_data_row_in_table, is_header_row_node};
use crate::a11y::value::is_child_selected;
use crate::objc::{catch_panic, Bool, Class, Id, NSRange, Sel, ENC_BOOL_0, NO, YES};
use crate::text_input::NS_NOT_FOUND;

const ENC_RANGE_0: &CStr = c"{_NSRange=QQ}@:";
const NOT_FOUND_RANGE: NSRange = NSRange {
    location: NS_NOT_FOUND,
    length: 0,
};

const ITEM_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (
        c"accessibilitySortDirection",
        on_sort_dir as *const c_void,
        c"q@:",
    ),
    (c"accessibilityIndex", on_row_index as *const c_void, c"q@:"),
    (
        c"isAccessibilitySelected",
        on_selected as *const c_void,
        ENC_BOOL_0,
    ),
    (
        c"accessibilityRowIndexRange",
        on_row_index_range as *const c_void,
        ENC_RANGE_0,
    ),
    (
        c"accessibilityColumnIndexRange",
        on_col_index_range as *const c_void,
        ENC_RANGE_0,
    ),
];

/// `register_table_item_methods` attaches row, header and cell selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_table_item_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, ITEM_METHODS) };
}

pub(crate) fn is_header_row(snapshot: &A11ySnapshot, node: &A11yNode) -> bool {
    is_header_row_node(snapshot, node)
}

pub(crate) fn data_row_ids(snapshot: &A11ySnapshot, node: &A11yNode) -> Vec<NodeId> {
    node.children
        .iter()
        .copied()
        .filter(|&cid| {
            snapshot
                .node(cid)
                .is_some_and(|c| is_data_row_in_table(snapshot, node, c))
        })
        .collect()
}

pub(crate) fn column_header_ids(snapshot: &A11ySnapshot, node: &A11yNode) -> Vec<NodeId> {
    let mut out = Vec::new();
    for &cid in &node.children {
        let Some(child) = snapshot.node(cid) else {
            continue;
        };
        if child.states.contains(States::INACCESSIBLE) {
            continue;
        }
        if child.role == Role::ColumnHeader {
            out.push(child.id);
        } else if is_header_row(snapshot, child) {
            collect_header_children(snapshot, child, &mut out);
        }
    }
    out
}

fn collect_header_children(snapshot: &A11ySnapshot, row: &A11yNode, out: &mut Vec<NodeId>) {
    for &hid in &row.children {
        let ok = snapshot.node(hid).is_some_and(|h| {
            h.role == Role::ColumnHeader && !h.states.contains(States::INACCESSIBLE)
        });
        if ok {
            out.push(hid);
        }
    }
}

pub(crate) fn collect_row_headers(snap: &A11ySnapshot, table: &A11yNode) -> Vec<NodeId> {
    let mut out = Vec::new();
    for rid in data_row_ids(snap, table) {
        let Some(row) = snap.node(rid) else {
            continue;
        };
        for &cid in &row.children {
            let ok = snap.node(cid).is_some_and(|c| {
                c.role == Role::RowHeader && !c.states.contains(States::INACCESSIBLE)
            });
            if ok {
                out.push(cid);
            }
        }
    }
    out
}

/// `selected_row_ids` lists the table's selected data rows.
pub(crate) fn selected_row_ids(snap: &A11ySnapshot, table: &A11yNode) -> Vec<NodeId> {
    let selected = |&rid: &NodeId| {
        snap.node(rid)
            .is_some_and(|r| r.states.contains(States::SELECTED))
    };
    data_row_ids(snap, table)
        .into_iter()
        .filter(selected)
        .collect()
}

/// `selected_cell_ids` lists the selected cells and row headers in the table's data rows.
pub(crate) fn selected_cell_ids(snap: &A11ySnapshot, table: &A11yNode) -> Vec<NodeId> {
    let mut out = Vec::new();
    for rid in data_row_ids(snap, table) {
        let Some(row) = snap.node(rid) else {
            continue;
        };
        for &cid in &row.children {
            let ok = snap.node(cid).is_some_and(|c| {
                matches!(c.role, Role::Cell | Role::RowHeader)
                    && c.states.contains(States::SELECTED)
                    && !c.states.contains(States::INACCESSIBLE)
            });
            if ok {
                out.push(cid);
            }
        }
    }
    out
}

pub(crate) fn is_visible(node: &A11yNode) -> bool {
    node.clip.map_or(!node.bounds.is_empty(), |c| {
        node.bounds.intersect(c).is_some()
    })
}

pub(crate) fn find_cell(
    snap: &A11ySnapshot,
    table: &A11yNode,
    row: usize,
    col: usize,
) -> Option<NodeId> {
    for rid in data_row_ids(snap, table) {
        let Some(row_node) = snap.node(rid) else {
            continue;
        };
        if let Some(&cid) = row_node
            .children
            .iter()
            .find(|&&cid| snap.node(cid).is_some_and(|c| cell_covers(c, row, col)))
        {
            return Some(cid);
        }
    }
    None
}

fn cell_covers(cell: &A11yNode, row: usize, col: usize) -> bool {
    if !matches!(cell.role, Role::Cell | Role::RowHeader)
        || cell.states.contains(States::INACCESSIBLE)
    {
        return false;
    }
    let Some(info) = cell.table_info else {
        return false;
    };
    let (Some(cr), Some(cc)) = (info.row, info.col) else {
        return false;
    };
    let row_end = cr.saturating_add(info.row_span.max(1));
    let col_end = cc.saturating_add(info.col_span.max(1));
    row >= cr && row < row_end && col >= cc && col < col_end
}

extern "C" fn on_sort_dir(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_live_node(this, |_, _, node| {
            match node.table_info.and_then(|t| t.sort) {
                Some(SortDirection::Ascending) => 1,
                Some(SortDirection::Descending) => 2,
                None => 0,
            }
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_row_index(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_live_node(this, |_, snap, node| {
            let idx = node
                .table_info
                .and_then(|t| t.row)
                .or_else(|| node.set_info.map(|s| s.position.saturating_sub(1)))
                .or_else(|| {
                    let parent = snap.node(node.parent?)?;
                    data_row_ids(snap, parent)
                        .iter()
                        .position(|&id| id == node.id)
                })
                .unwrap_or(0);
            idx.min(isize::MAX as usize) as isize
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_selected(this: Id, _cmd: Sel) -> Bool {
    catch_panic(NO, || {
        with_live_node(
            this,
            |_, _, node| if is_child_selected(node) { YES } else { NO },
        )
        .unwrap_or(NO)
    })
}

extern "C" fn on_row_index_range(this: Id, _cmd: Sel) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        with_live_node(this, |_, _, node| {
            let info = node.table_info?;
            Some(NSRange {
                location: info.row?,
                length: info.row_span.max(1),
            })
        })
        .flatten()
        .unwrap_or(NOT_FOUND_RANGE)
    })
}

extern "C" fn on_col_index_range(this: Id, _cmd: Sel) -> NSRange {
    catch_panic(NOT_FOUND_RANGE, || {
        with_live_node(this, |_, _, node| {
            let info = node.table_info?;
            Some(NSRange {
                location: info.col?,
                length: info.col_span.max(1),
            })
        })
        .flatten()
        .unwrap_or(NOT_FOUND_RANGE)
    })
}
