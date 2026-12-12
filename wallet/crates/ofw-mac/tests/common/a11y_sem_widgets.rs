//! Mock widgets for testing AX custom action ids, status tables and leaf lists.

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
            row: None,
            col: None,
            row_span: 0,
            col_span: 0,
            sort: None,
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
