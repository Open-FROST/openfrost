//! Mock widgets for testing AX custom action ids, status tables, ownership and leaf lists.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, CustomAction, Event, EventCx,
    Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, TableInfo, Widget,
};

pub struct DupCustomWidget {
    pub id: NodeId,
    pub include_second: Rc<Cell<bool>>,
    pub log: Rc<RefCell<Vec<String>>>,
}

impl Widget for DupCustomWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(100.0, 30.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Button,
            "Item",
            b.bounds(Size::new(100.0, 30.0)),
        );
        node.actions.custom.push(CustomAction {
            id: "edit_a".into(),
            name: "Edit".into(),
        });
        if self.include_second.get() {
            node.actions.custom.push(CustomAction {
                id: "edit_b".into(),
                name: "Edit".into(),
            });
        }
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.id {
            if let A11yAction::Custom(cid) = a {
                self.log.borrow_mut().push(cid);
                return A11yResult::Handled;
            }
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct EmptyStatusTable {
    pub table_id: NodeId,
    pub status_row_id: NodeId,
    pub status_text_id: NodeId,
}

impl Widget for EmptyStatusTable {
    fn id(&self) -> NodeId {
        self.table_id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(300.0, 120.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut tbl = A11yNode::new(
            self.table_id,
            Role::Table,
            "Empty",
            b.bounds(Size::new(300.0, 120.0)),
        );
        tbl.table_info = Some(TableInfo {
            rows: 0,
            cols: 2,
            ..ONE_BY_ONE
        });
        let (rid, tid) = (self.status_row_id, self.status_text_id);
        Some(b.with_node(tbl, |b| {
            let row = A11yNode::new(rid, Role::Row, "Loading", b.bounds(Size::new(300.0, 30.0)));
            b.with_node(row, |b| {
                let txt =
                    A11yNode::new(tid, Role::Text, "No rows", b.bounds(Size::new(300.0, 30.0)));
                b.add_leaf(txt);
            });
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct LeafListWidget {
    pub list_id: NodeId,
    pub item_id: NodeId,
}

impl Widget for LeafListWidget {
    fn id(&self) -> NodeId {
        self.list_id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(200.0, 80.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let list = A11yNode::new(
            self.list_id,
            Role::List,
            "Peers",
            b.bounds(Size::new(200.0, 80.0)),
        );
        let item_id = self.item_id;
        Some(b.with_node(list, |b| {
            let mut item = A11yNode::new(
                item_id,
                Role::ListItem,
                "Peer 1",
                b.bounds(Size::new(200.0, 28.0)),
            );
            item.states = States::SELECTED;
            b.add_leaf(item);
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct OwnsHiddenCellWidget {
    pub grp_id: NodeId,
    pub popup_id: NodeId,
    pub owner_id: NodeId,
    pub hidden_grp: NodeId,
    pub hidden_btn: NodeId,
    pub table_id: NodeId,
    pub row_id: NodeId,
    pub cell_id: NodeId,
    pub presses: Rc<Cell<usize>>,
}

/// `ONE_BY_ONE` is the table metadata of a one-row, one-column table; parts set their coordinates.
const ONE_BY_ONE: TableInfo = TableInfo {
    rows: 1,
    cols: 1,
    row: None,
    col: None,
    row_span: 1,
    col_span: 1,
    sort: None,
};

fn build_selected_cell_table(
    b: &mut A11yBuilder,
    table_id: NodeId,
    row_id: NodeId,
    cell_id: NodeId,
) -> NodeId {
    let s = Size::new(100.0, 28.0);
    let mut tbl = A11yNode::new(table_id, Role::Table, "T", b.bounds(s));
    tbl.table_info = Some(ONE_BY_ONE);
    let in_row = Some(TableInfo {
        row: Some(0),
        ..ONE_BY_ONE
    });
    b.with_node(tbl, |b| {
        let mut row = A11yNode::new(row_id, Role::Row, "R", b.bounds(s));
        row.table_info = in_row;
        b.with_node(row, |b| {
            let mut cell = A11yNode::new(cell_id, Role::RowHeader, "C", b.bounds(s));
            (cell.states, cell.table_info) = (States::SELECTED, in_row);
            b.add_leaf(cell);
        });
    })
}

impl Widget for OwnsHiddenCellWidget {
    fn id(&self) -> NodeId {
        self.grp_id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(300.0, 120.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let s = Size::new(100.0, 28.0);
        let grp = A11yNode::new(self.grp_id, Role::Group, "G", b.bounds(s));
        let _ = b.with_node(grp, |b| {
            b.add_leaf(A11yNode::new(
                self.popup_id,
                Role::Button,
                "Pop",
                b.bounds(s),
            ));
        });
        let mut owner = A11yNode::new(self.owner_id, Role::Button, "Own", b.bounds(s));
        owner.relations.owns.push(self.popup_id);
        let _ = b.add_leaf(owner);
        let mut hgrp = A11yNode::new(self.hidden_grp, Role::Group, "H", b.bounds(s));
        hgrp.states = States::INACCESSIBLE;
        let _ = b.with_node(hgrp, |b| {
            let mut hb = A11yNode::new(self.hidden_btn, Role::Button, "HB", b.bounds(s));
            hb.actions.press = true;
            b.add_leaf(hb);
        });
        Some(build_selected_cell_table(
            b,
            self.table_id,
            self.row_id,
            self.cell_id,
        ))
    }
    fn perform_a11y(&mut self, id: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.hidden_btn {
            self.presses.set(self.presses.get() + 1);
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct ToggleCollisionWidget {
    pub id: NodeId,
    pub log: Rc<RefCell<Vec<A11yAction>>>,
}

impl Widget for ToggleCollisionWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(100.0, 28.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut row = A11yNode::new(self.id, Role::Row, "Row", b.bounds(Size::new(100.0, 28.0)));
        row.actions.press = true;
        row.actions.toggle = true;
        row.actions.custom.push(CustomAction {
            id: "__ofw_toggle_selection".into(),
            name: "Custom".into(),
        });
        Some(b.add_leaf(row))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.id {
            self.log.borrow_mut().push(a);
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
