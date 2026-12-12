//! This module implements table-container `NSAccessibility` selectors and on-demand cell materialization.

use std::ffi::{c_void, CStr};

use ofw_ui::{A11yAction, A11yNode, A11yResult, A11ySnapshot, NodeId, Role, States};

use crate::a11y::objc_ext::ns_array;
use crate::a11y::runtime::{add_methods, child_element_ptrs, element_ptr_for, with_live_node};
use crate::a11y::table_item::{
    collect_row_headers, column_header_ids, data_row_ids, find_cell, is_header_row,
};
use crate::app::catch_app_panic;
use crate::app_host::perform_a11y_action;
use crate::objc::{catch_panic, Class, Id, OwnedObj, Sel, NIL};

const TABLE_METHODS: &[(&CStr, *const c_void, &CStr)] = &[
    (c"accessibilityRows", on_rows as *const c_void, c"@@:"),
    (
        c"accessibilityVisibleRows",
        on_visible_rows as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilitySelectedRows",
        on_selected_rows as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityRowCount",
        on_row_count as *const c_void,
        c"q@:",
    ),
    (
        c"accessibilityColumnCount",
        on_col_count as *const c_void,
        c"q@:",
    ),
    (c"accessibilityHeader", on_header as *const c_void, c"@@:"),
    (
        c"accessibilityColumnHeaderUIElements",
        on_col_headers as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityColumns",
        on_col_headers as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityVisibleColumns",
        on_visible_cols as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityRowHeaderUIElements",
        on_row_headers as *const c_void,
        c"@@:",
    ),
    (
        c"accessibilityCellForColumn:row:",
        on_cell_for_col_row as *const c_void,
        c"@@:qq",
    ),
];

/// `register_table_methods` attaches table-container selectors on `OFAccessibilityElement`.
///
/// # Safety
///
/// `cls` must be an un-registered `OFAccessibilityElement` class pair.
pub(crate) unsafe fn register_table_methods(cls: Class) {
    // SAFETY: Caller guarantees `cls` is un-registered and every IMP matches its encoding.
    unsafe { add_methods(cls, TABLE_METHODS) };
}

fn ns_array_for_ids(ids: Vec<NodeId>) -> Id {
    let ptrs = child_element_ptrs(&ids);
    // SAFETY: Every pointer in `ptrs` is a live `OFAccessibilityElement` owned by `STATE`.
    unsafe { ns_array(&ptrs) }
}

extern "C" fn on_rows(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| data_row_ids(snap, node)) else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

extern "C" fn on_visible_rows(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| {
            data_row_ids(snap, node)
                .into_iter()
                .filter(|&rid| row_is_visible(snap, rid))
                .collect::<Vec<_>>()
        }) else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

fn row_is_visible(snap: &A11ySnapshot, rid: NodeId) -> bool {
    snap.node(rid).is_some_and(|r| {
        r.clip
            .map_or(!r.children.is_empty(), |c| r.bounds.intersect(c).is_some())
    })
}

extern "C" fn on_selected_rows(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| {
            data_row_ids(snap, node)
                .into_iter()
                .filter(|&rid| {
                    snap.node(rid)
                        .is_some_and(|r| r.states.contains(States::SELECTED))
                })
                .collect::<Vec<_>>()
        }) else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

extern "C" fn on_row_count(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_live_node(this, |_, _, node| {
            node.table_info
                .map_or(0, |t| t.rows.min(isize::MAX as usize) as isize)
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_col_count(this: Id, _cmd: Sel) -> isize {
    catch_panic(0, || {
        with_live_node(this, |_, _, node| {
            node.table_info
                .map_or(0, |t| t.cols.min(isize::MAX as usize) as isize)
        })
        .unwrap_or(0)
    })
}

extern "C" fn on_header(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let target = with_live_node(this, |_, snap, node| {
            node.children.iter().copied().find(|&cid| {
                snap.node(cid).is_some_and(|c| {
                    !c.states.contains(States::INACCESSIBLE) && is_header_row(snap, c)
                })
            })
        })
        .flatten();
        target.map(element_ptr_for).unwrap_or(NIL)
    })
}

extern "C" fn on_col_headers(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| column_header_ids(snap, node, false))
        else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

extern "C" fn on_visible_cols(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| column_header_ids(snap, node, true))
        else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

extern "C" fn on_row_headers(this: Id, _cmd: Sel) -> Id {
    catch_panic(NIL, || {
        let Some(ids) = with_live_node(this, |_, snap, node| collect_row_headers(snap, node))
        else {
            return NIL;
        };
        ns_array_for_ids(ids)
    })
}

enum CellLookup {
    Found(NodeId),
    Scroll(NodeId),
}

fn lookup_cell_or_scroll(
    snap: &A11ySnapshot,
    table: &A11yNode,
    row: usize,
    col: usize,
) -> Option<CellLookup> {
    if table.role != Role::Table {
        return None;
    }
    if let Some(info) = table.table_info {
        if row >= info.rows || col >= info.cols {
            return None;
        }
    }
    if let Some(cell) = find_cell(snap, table, row, col) {
        return Some(CellLookup::Found(cell));
    }
    table
        .actions
        .scroll_to
        .then_some(CellLookup::Scroll(table.id))
}

extern "C" fn on_cell_for_col_row(this: Id, _cmd: Sel, column: isize, row: isize) -> Id {
    catch_app_panic(NIL, || {
        if this.is_null() || column < 0 || row < 0 {
            return NIL;
        }
        let (col, row_idx) = (column as usize, row as usize);
        let first = with_live_node(this, |_, snap, node| {
            lookup_cell_or_scroll(snap, node, row_idx, col)
        })
        .flatten();
        match first {
            Some(CellLookup::Found(cell_id)) => element_ptr_for(cell_id),
            Some(CellLookup::Scroll(table_id)) => {
                scroll_and_lookup_cell(this, table_id, row_idx, col)
            }
            None => NIL,
        }
    })
}

fn scroll_and_lookup_cell(this: Id, table_id: NodeId, row_idx: usize, col: usize) -> Id {
    // SAFETY: `with_live_node` verified `this` is a live `OFAccessibilityElement` owned by
    // `STATE` on this thread; retaining keeps it valid if sync retires it.
    let keep = unsafe { OwnedObj::retain(this) };
    let res = perform_a11y_action(table_id, A11yAction::ScrollToRow(row_idx), None);
    if res != A11yResult::Handled {
        return NIL;
    }
    let found = with_live_node(keep.as_ptr(), |_, snap, node| {
        find_cell(snap, node, row_idx, col)
    })
    .flatten();
    found.map(element_ptr_for).unwrap_or(NIL)
}
