//! These tests verify that the reach and the key delivery read one first node for a widget: the
//! first of its nodes the snapshot publishes. A widget whose first node the seal removed takes keys
//! at the origin of its first published node.

mod place_support;
mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use place_support::{holder, Mode};
use publisher_support::{node, PART_SIZE};

/// `BUTTON_AT` is where the `Echoer`'s button sits, apart from the origin a walk starts at.
const BUTTON_AT: Point = Point::new(30.0, 40.0);

/// `Owner` publishes a secure field that owns `owned`, so the seal removes that node.
struct Owner {
    id: NodeId,
    owned: NodeId,
}

/// `Echoer` publishes a text node under `echo` first, then a focusable button under `button`. It
/// records the origin of the last event it got.
struct Echoer {
    id: NodeId,
    echo: NodeId,
    button: NodeId,
    origin: Rc<Cell<Option<Point>>>,
}

impl Widget for Owner {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::SecureTextField, b);
        field.states = States::EDITABLE;
        field.relations.owns.push(self.owned);
        Some(b.add_leaf(field))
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

impl Widget for Echoer {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        self.origin.set(Some(cx.origin()));
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.button]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let echo = b.add_leaf(node(self.echo, Role::Text, b));
        let mut button = node(self.button, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.bounds = Rect::new(BUTTON_AT.x, BUTTON_AT.y, 20.0, 10.0);
        let _ = b.add_leaf(button);
        Some(echo)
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

/// `sealed_first` mounts an `Owner` that seals the first node of an `Echoer` beside it. It gives
/// the app, the echo's id, the button's id and where the echoer last heard an event.
fn sealed_first() -> (App, NodeId, NodeId, Rc<Cell<Option<Point>>>) {
    let (echo, button) = (NodeId::next(), NodeId::next());
    let origin = Rc::new(Cell::new(None));
    let echoer = Echoer {
        id: NodeId::next(),
        echo,
        button,
        origin: origin.clone(),
    };
    let owner = Owner {
        id: NodeId::next(),
        owned: echo,
    };
    let root = holder(None, Mode::Place, vec![Box::new(owner), Box::new(echoer)]);
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    (app, echo, button, origin)
}

#[test]
fn a_widget_whose_first_node_the_seal_removed_takes_keys_at_its_first_published_node() {
    let (mut app, echo, button, origin) = sealed_first();
    assert!(
        app.a11y_snapshot().node(echo).is_none(),
        "the seal kept the echo"
    );
    assert!(app.set_focus(Some(button)).0, "the button took no focus");
    let _ = app.handle(Event::Key {
        key: Key::Char('p'),
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(
        origin.get(),
        Some(BUTTON_AT),
        "the key came at another origin"
    );
}
