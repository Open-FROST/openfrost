//! These tests verify that two widgets whose ids resolve to one live id lock the window, wherever
//! they sit in the tree. A wrapper that answers its first field's id is one such pair. A container
//! that places the field by mistake places the wrapper, the child it lists in that slot.

mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};
use publisher_support::{node, PART_SIZE};

/// `Field` publishes a focusable secure field under its id. It counts the events it gets.
struct Field {
    id: NodeId,
    heard: Rc<Cell<usize>>,
}

/// `Wrapper` holds its field at its first byte and answers the field's id. It lists the field as
/// its one child while `open`, and hides it otherwise. It counts its builds and the events it gets.
#[repr(C)]
struct Wrapper {
    inner: Field,
    open: bool,
    built: Rc<Cell<usize>>,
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
        self.heard.set(self.heard.get() + 1);
        Handled::Yes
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
        self.built.set(self.built.get() + 1);
        None
    }
    fn children(&self) -> Vec<&dyn Widget> {
        if self.open {
            vec![&self.inner]
        } else {
            Vec::new()
        }
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.open {
            vec![&mut self.inner]
        } else {
            Vec::new()
        }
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

/// `Ears` holds what a mounted host's wrapper and field did.
struct Ears {
    id: NodeId,
    field: Rc<Cell<usize>>,
    wrapper: Rc<Cell<usize>>,
    built: Rc<Cell<usize>>,
}

/// `mount` mounts a host whose wrapper lists its field when `open`, and gives what they did.
fn mount(open: bool) -> (App, Ears) {
    let id = NodeId::next();
    let ears = Ears {
        id,
        field: Rc::new(Cell::new(0)),
        wrapper: Rc::new(Cell::new(0)),
        built: Rc::new(Cell::new(0)),
    };
    let inner = Field {
        id,
        heard: ears.field.clone(),
    };
    let wrapper = Wrapper {
        inner,
        open,
        built: ears.built.clone(),
        heard: ears.wrapper.clone(),
    };
    let host = Host {
        id: NodeId::next(),
        wrapper,
    };
    (App::new(Box::new(host), Theme::light()), ears)
}

/// `type_s` focuses `id` and types a key.
fn type_s(app: &mut App, id: NodeId) {
    let _ = app.set_focus(Some(id));
    let _ = app.handle(Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    });
}

#[test]
fn a_wrapper_and_its_field_on_one_id_lock_the_window_when_the_field_is_placed() {
    let (mut app, ears) = mount(true);
    let locked = app.is_locked();
    type_s(&mut app, ears.id);
    assert_eq!(
        ears.wrapper.get(),
        0,
        "the wrapper heard a key typed into the field"
    );
    assert!(locked, "the wrapper and its field share an id");
}

#[test]
fn a_cancel_under_that_lock_reaches_the_field_and_not_the_wrapper() {
    let (mut app, ears) = mount(true);
    assert!(app.is_locked(), "the wrapper and its field share an id");
    let _ = app.cancel_composition(ears.id);
    assert_eq!(ears.wrapper.get(), 0, "the wrapper got the field's cancel");
    assert_eq!(ears.field.get(), 1, "the field missed its cancel");
}

#[test]
fn placing_a_closed_wrappers_hidden_field_builds_the_wrapper_and_not_the_field() {
    let (mut app, ears) = mount(false);
    assert_eq!(
        ears.built.get(),
        1,
        "the toolkit built the field in the wrapper's slot"
    );
    let snapshot = app.a11y_snapshot();
    assert!(
        snapshot.node(ears.id).is_none(),
        "the hidden field published its node"
    );
    type_s(&mut app, ears.id);
    assert_eq!(
        ears.wrapper.get(),
        0,
        "the wrapper heard a key for its hidden field"
    );
    assert_eq!(ears.field.get(), 0, "the hidden field heard a key");
}
