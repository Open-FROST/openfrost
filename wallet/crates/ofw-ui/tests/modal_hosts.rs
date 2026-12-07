//! These tests verify that a widget that publishes a modal node says where each of its children
//! goes. A host that leaves a child to the toolkit locks the window, because the toolkit would
//! place that child inside the modal. A dialog that places its content inside its modal node
//! keeps the window unlocked, and the content takes input.

mod place_support;
mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::{ear, Ear, Heard};
use publisher_support::{node, PART_SIZE};

/// `Place` names where a `Host` puts its child.
#[derive(Clone, Copy)]
enum Place {
    /// The host places the child inside its modal node.
    Inside,
    /// The host places no child, so the toolkit places it.
    Left,
}

/// `Host` publishes a modal dialog under its own id and puts its one child as `place` says. It
/// hands every event to the child.
struct Host {
    id: NodeId,
    place: Place,
    child: Ear,
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::new(0.0, 0.0, PART_SIZE.w, PART_SIZE.h);
        cx.dispatch_child(rect, &mut self.child, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = node(self.id, Role::Dialog, b);
        dialog.states = States::MODAL;
        Some(match self.place {
            Place::Inside => b.with_node(dialog, |b| {
                let _ = b.build_child(&self.child);
            }),
            Place::Left => b.add_leaf(dialog),
        })
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

/// `mount` opens a host that puts a child with a focusable button as `place` says. It gives the
/// app, the button's id and what the child heard.
fn mount(place: Place) -> (App, NodeId, Heard) {
    let button = NodeId::next();
    let child = ear(Some(button));
    let heard = child.heard.clone();
    let host = Host {
        id: NodeId::next(),
        place,
        child,
    };
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    (app, button, heard)
}

/// `inputs` lists a click on the button, Escape, a typed key and typed text.
fn inputs() -> Vec<Event> {
    let key = |key| Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    };
    let press = Event::MouseDown {
        at: Point::new(4.0, 4.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    vec![
        press,
        key(Key::Escape),
        key(Key::Char('b')),
        Event::Text("b".into()),
    ]
}

#[test]
fn a_modal_host_that_leaves_a_child_to_the_toolkit_locks_the_window() {
    let (mut app, button, heard) = mount(Place::Left);
    assert!(
        app.is_locked(),
        "the toolkit placed the child inside the modal"
    );
    let _ = app.set_focus(Some(button));
    for ev in inputs() {
        let _ = app.handle(ev);
    }
    let _ = app.deliver_to(button, Event::MenuCommand(1));
    assert!(
        heard.borrow().is_empty(),
        "the child heard {:?}",
        heard.borrow()
    );
}

#[test]
fn a_dialog_that_places_its_content_inside_its_modal_node_takes_input() {
    let (mut app, button, heard) = mount(Place::Inside);
    assert!(!app.is_locked(), "a placed child locked the window");
    assert!(app.set_focus(Some(button)).0, "the content took no focus");
    for ev in inputs() {
        let _ = app.handle(ev);
    }
    assert_eq!(
        heard.borrow().len(),
        inputs().len(),
        "the content missed input"
    );
}
