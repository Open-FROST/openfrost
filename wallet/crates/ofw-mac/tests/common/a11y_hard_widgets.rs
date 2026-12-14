//! Mock widgets for Commit 1 accessibility hardening regression tests.

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Announcement, Cursor, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, NodeId, PaintCx, Point, Role, Size, States,
    TableInfo, Widget,
};

#[derive(Clone, Copy)]
pub enum VanishMode {
    Lock,
    Remove,
}

pub struct VanishingTable {
    pub table_id: NodeId,
    pub dup_id: NodeId,
    pub vanished: Rc<Cell<bool>>,
    pub mode: VanishMode,
}

impl Widget for VanishingTable {
    fn id(&self) -> NodeId {
        self.table_id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(200.0, 80.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(200.0, 80.0));
        if self.vanished.get() {
            return match self.mode {
                VanishMode::Remove => None,
                VanishMode::Lock => {
                    let _ = b.add_leaf(A11yNode::new(self.dup_id, Role::Button, "A", bounds));
                    Some(b.add_leaf(A11yNode::new(self.dup_id, Role::Button, "B", bounds)))
                }
            };
        }
        let mut node = A11yNode::new(self.table_id, Role::Table, "Tx", bounds);
        node.actions.scroll_to = true;
        node.table_info = Some(TableInfo {
            rows: 10,
            cols: 1,
            row: None,
            col: None,
            row_span: 1,
            col_span: 1,
            sort: None,
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.table_id && matches!(action, A11yAction::ScrollToRow(_)) {
            self.vanished.set(true);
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

pub struct EffectEmitWidget {
    pub id: NodeId,
}

impl Widget for EffectEmitWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if matches!(
            ev,
            Event::Key {
                key: Key::Enter,
                down: true,
                ..
            }
        ) {
            cx.set_cursor(self, Cursor::Pointer);
            cx.set_clipboard(self, "headless-never-writes-pasteboard".into());
            cx.announce(self, Announcement::polite("headless-silent"));
            let spec = MenuSpec {
                items: vec![MenuEntry::Item {
                    id: 1,
                    title: "Copy".into(),
                    key: None,
                    enabled: true,
                }],
            };
            cx.show_menu(self, spec, Point::new(10.0, 10.0));
            return Handled::Yes;
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Button,
            "Emit",
            b.bounds(Size::new(120.0, 32.0)),
        );
        node.states = States::FOCUSABLE;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
