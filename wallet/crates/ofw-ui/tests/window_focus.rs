//! These tests hold where `Event::FocusWindow` goes.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

/// `BlurSpy` is a focusable field that records the window focus events it receives.
struct BlurSpy {
    id: NodeId,
    seen: Rc<RefCell<Vec<bool>>>,
}

impl Widget for BlurSpy {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 28.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::FocusWindow(active) = ev else {
            return Handled::No;
        };
        self.seen.borrow_mut().push(*active);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Memo",
            b.bounds(Size::new(120.0, 28.0)),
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

#[test]
fn the_focused_widget_learns_that_the_window_lost_focus() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let spy = BlurSpy {
        id: NodeId::next(),
        seen: seen.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(spy)), Theme::light());
    app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    app.handle(Event::FocusWindow(false));
    app.handle(Event::FocusWindow(true));
    assert_eq!(*seen.borrow(), vec![false, true]);
}
