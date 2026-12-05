//! Leaf test widget that publishes a focusable modal dialog node under its own id while its flag
//! is set, and counts the clicks it receives. It ignores every key, Escape included.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Widget,
};

const SIZE: Size = Size::new(100.0, 40.0);

pub struct ModalCard {
    id: NodeId,
    node_id: NodeId,
    open: Rc<RefCell<bool>>,
    clicks: Rc<RefCell<usize>>,
}

impl ModalCard {
    pub fn new(id: NodeId, open: Rc<RefCell<bool>>, clicks: Rc<RefCell<usize>>) -> ModalCard {
        ModalCard {
            id,
            node_id: id,
            open,
            clicks,
        }
    }

    /// `orphaned` publishes the modal node under an id that matches no widget.
    pub fn orphaned(mut self) -> ModalCard {
        self.node_id = NodeId::next();
        self
    }
}

impl Widget for ModalCard {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        SIZE
    }

    fn paint(&self, _cx: &mut PaintCx) {}

    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::MouseDown { .. }) {
            *self.clicks.borrow_mut() += 1;
            return Handled::Yes;
        }
        Handled::No
    }

    fn focusable(&self) -> bool {
        *self.open.borrow()
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !*self.open.borrow() {
            return None;
        }
        let mut node = A11yNode::new(self.node_id, Role::Dialog, "Approve", b.bounds(SIZE));
        node.states = States::MODAL | States::FOCUSABLE;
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
