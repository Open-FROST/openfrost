//! These tests verify that a widget that publishes a modal node says where each of its children
//! goes. A host that leaves a child to the toolkit locks the window, because the toolkit would
//! place that child inside the modal. A dialog that places its content inside its modal node
//! keeps the window unlocked, and the content takes input. A node the content hides inside the
//! modal still counts as inside.

mod place_support;
mod publisher_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::{ear, Heard};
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
    child: Box<dyn Widget>,
}

/// `Parts` publishes a button for each of `parts`, under its id and with its states. Each
/// focusable part is a focus stop. It records every event it gets.
struct Parts {
    id: NodeId,
    parts: Vec<(NodeId, States)>,
    heard: Heard,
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
        cx.dispatch_child(rect, self.child.as_mut(), ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = node(self.id, Role::Dialog, b);
        dialog.states = States::MODAL;
        Some(match self.place {
            Place::Inside => b.with_node(dialog, |b| {
                let _ = b.build_child(self.child.as_ref());
            }),
            Place::Left => b.add_leaf(dialog),
        })
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

impl Widget for Parts {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        let focusable = self
            .parts
            .iter()
            .filter(|(_, s)| s.contains(States::FOCUSABLE));
        focusable.map(|&(id, _)| id).collect()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let ids: Vec<NodeId> = (self.parts.iter())
            .map(|&(id, states)| {
                let mut part = node(id, Role::Button, b);
                part.states = states;
                b.add_leaf(part)
            })
            .collect();
        ids.first().copied()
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

/// `mount` opens a host that puts a child with a focusable button as `place` says. It gives the
/// app, the button's id and what the child heard.
fn mount(place: Place) -> (App, NodeId, Heard) {
    let button = NodeId::next();
    let child = ear(Some(button));
    let heard = child.heard.clone();
    (open(place, Box::new(child)), button, heard)
}

/// `open` mounts a host that puts `child` as `place` says.
fn open(place: Place, child: Box<dyn Widget>) -> App {
    let host = Host {
        id: NodeId::next(),
        place,
        child,
    };
    let mut app = App::new(Box::new(host), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    app
}

/// `parts_inside` opens a dialog with a `Parts` of `parts` inside its modal node, and gives what
/// the parts heard.
fn parts_inside(parts: Vec<(NodeId, States)>) -> (App, Heard) {
    let heard = Heard::default();
    let child = Parts {
        id: NodeId::next(),
        parts,
        heard: heard.clone(),
    };
    (open(Place::Inside, Box::new(child)), heard)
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

#[test]
fn a_widget_that_hides_one_of_its_nodes_inside_a_modal_takes_keys() {
    let button = NodeId::next();
    let parts = vec![
        (button, States::FOCUSABLE),
        (NodeId::next(), States::INACCESSIBLE),
    ];
    let (mut app, heard) = parts_inside(parts);
    assert!(
        app.set_focus(Some(button)).0,
        "the visible button took no focus"
    );
    let _ = app.handle(inputs().remove(2));
    assert_eq!(heard.borrow().len(), 1, "the widget missed the key");
}

#[test]
fn a_hidden_leaf_inside_a_modal_takes_clicks() {
    let (mut app, heard) = parts_inside(vec![(NodeId::next(), States::INACCESSIBLE)]);
    let _ = app.handle(inputs().remove(0));
    assert_eq!(heard.borrow().len(), 1, "the hidden leaf missed the click");
}
