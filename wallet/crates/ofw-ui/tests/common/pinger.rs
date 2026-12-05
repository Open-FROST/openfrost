//! Focusable button test widget that reports its own state change with an explicit event naming
//! its widget id.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled,
    Key, LayoutCx, NodeId, PaintCx, Role, Size, States, Widget,
};

const SIZE: Size = Size::new(80.0, 32.0);

pub struct Pinger {
    id: NodeId,
}

impl Pinger {
    pub fn new(id: NodeId) -> Pinger {
        Pinger { id }
    }
}

impl Widget for Pinger {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        SIZE
    }

    fn paint(&self, _cx: &mut PaintCx) {}

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Enter,
                down: true,
                ..
            }
        ) {
            cx.emit_a11y(A11yEvent::StateChanged(self.id));
            return Handled::Yes;
        }
        Handled::No
    }

    fn focusable(&self) -> bool {
        true
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "Ping", b.bounds(SIZE));
        node.states = States::FOCUSABLE;
        node.actions.focus = true;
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
