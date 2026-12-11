//! Minimal button widget for integration tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Rect, Role, Size, States, Widget,
};

pub struct TestButton {
    id: NodeId,
    name: String,
    pref: Size,
    size: Size,
    disabled: bool,
    presses: Rc<RefCell<usize>>,
}

impl TestButton {
    pub fn new(id: NodeId, name: &str, pref: Size, presses: Rc<RefCell<usize>>) -> TestButton {
        TestButton {
            id,
            name: name.to_string(),
            pref,
            size: Size::ZERO,
            disabled: false,
            presses,
        }
    }

    pub fn disabled(mut self) -> TestButton {
        self.disabled = true;
        self
    }

    fn press(&mut self) -> A11yResult {
        if self.disabled {
            return A11yResult::Rejected;
        }
        *self.presses.borrow_mut() += 1;
        A11yResult::Handled
    }
}

impl Widget for TestButton {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(self.pref.w.min(max.w), self.pref.h.min(max.h));
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        let color = if self.disabled {
            cx.theme().line
        } else {
            cx.theme().surface_alt
        };
        cx.fill_rect(Rect::new(0.0, 0.0, self.size.w, self.size.h), color);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.disabled {
            return Handled::No;
        }
        if matches!(
            ev,
            Event::Key {
                key: Key::Enter | Key::Space,
                down: true,
                ..
            }
        ) {
            self.press();
            cx.request_redraw(self);
            return Handled::Yes;
        }
        Handled::No
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, &self.name, builder.bounds(self.size));
        node.states.set(States::FOCUSABLE, !self.disabled);
        node.states.set(States::DISABLED, self.disabled);
        if !self.disabled {
            node.actions.press = true;
            node.actions.focus = true;
        }
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::Press => self.press(),
            A11yAction::Focus if !self.disabled => A11yResult::Handled,
            _ => A11yResult::Unsupported,
        }
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
