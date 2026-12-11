//! Focusable button test widget that reports its own state change with an explicit event naming
//! its widget id. On `x` it also claims lifecycle and focus events that only the core may derive.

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
        let Event::Key {
            key, down: true, ..
        } = ev
        else {
            return Handled::No;
        };
        match key {
            Key::Enter => cx.emit_a11y(self, A11yEvent::StateChanged(self.id)),
            Key::Char('x') => {
                cx.emit_a11y(self, A11yEvent::Destroyed(self.id));
                cx.emit_a11y(self, A11yEvent::Created(self.id));
                cx.emit_a11y(self, A11yEvent::FocusChanged(self.id));
            }
            _ => return Handled::No,
        }
        Handled::Yes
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
