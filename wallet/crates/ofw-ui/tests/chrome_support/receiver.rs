//! Command receiver widget fixture for `tests/menu.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Widget,
};

pub struct CmdReceiver {
    pub id: NodeId,
    pub disabled: bool,
    pub received: Rc<RefCell<Vec<u32>>>,
}

impl Widget for CmdReceiver {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if let Event::MenuCommand(c) = *ev {
            self.received.borrow_mut().push(c);
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(120.0, 32.0);
        let mut n = A11yNode::new(self.id, Role::Button, "Opener", b.bounds(sz));
        if self.disabled {
            n.states.insert(States::DISABLED);
        } else {
            n.states.insert(States::FOCUSABLE);
            n.actions.focus = true;
        }
        Some(b.add_leaf(n))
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
