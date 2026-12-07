//! These tests verify that two widgets whose ids resolve to one live id lock the window, wherever
//! they sit in the tree. A wrapper that answers its first field's id is one such pair, even when a
//! container places the field in the wrapper's slot by mistake.

mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};
use publisher_support::{node, PART_SIZE};

/// `Field` publishes a focusable secure field under its id.
struct Field {
    id: NodeId,
}

/// `Wrapper` holds its field at its first byte, answers the field's id and lists the field as its
/// one child. It counts the events it gets.
#[repr(C)]
struct Wrapper {
    inner: Field,
    heard: Rc<Cell<usize>>,
}

/// `Host` lists its wrapper and places the wrapper's field instead.
struct Host {
    id: NodeId,
    wrapper: Wrapper,
}

/// `widget_body` implements the parts of [`Widget`] that every widget here shares.
macro_rules! widget_body {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Field {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::SecureTextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Wrapper {
    widget_body!();
    fn id(&self) -> NodeId {
        self.inner.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        self.heard.set(self.heard.get() + 1);
        Handled::Yes
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

impl Widget for Host {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.wrapper.inner)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.wrapper]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.wrapper]
    }
}

#[test]
fn a_wrapper_and_its_field_on_one_id_lock_the_window_when_the_field_is_placed() {
    let id = NodeId::next();
    let heard = Rc::new(Cell::new(0));
    let wrapper = Wrapper {
        inner: Field { id },
        heard: heard.clone(),
    };
    let host = Host {
        id: NodeId::next(),
        wrapper,
    };
    let mut app = App::new(Box::new(host), Theme::light());
    let locked = app.is_locked();
    let _ = app.set_focus(Some(id));
    let _ = app.handle(Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(
        heard.get(),
        0,
        "the wrapper heard a key typed into the field"
    );
    assert!(locked, "the wrapper and its field share an id");
}
