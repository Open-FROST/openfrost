//! These tests hold modal input isolation. While a modal is open, keys reach only the widgets
//! inside it, and pointer events reach only those widgets and the ancestors that route to them.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{EscHandler, ModalCard, PointerProbe, TestButton};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Column, Event, EventCx, Handled, Key,
    LayoutCx, Mods, MouseButton, NodeId, PaintCx, Point, Rect, Size, Theme, Widget,
};

/// `KeySpy` wraps a child and consumes every key that reaches it, like a window-wide shortcut.
struct KeySpy {
    id: NodeId,
    keys: Rc<RefCell<Vec<Key>>>,
    child: Box<dyn Widget>,
    size: Size,
}

impl Widget for KeySpy {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.child.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Key {
                key, down: true, ..
            } => {
                self.keys.borrow_mut().push(*key);
                Handled::Yes
            }
            _ => cx.dispatch_child(
                ofw_ui::Rect::new(0.0, 0.0, 200.0, 120.0),
                &mut *self.child,
                ev,
            ),
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

/// `LeafModal` publishes its modal node as a leaf and its child's nodes beside it, so the child
/// sits below the modal widget but outside the modal node.
struct LeafModal {
    id: NodeId,
    child: Box<dyn Widget>,
}

impl Widget for LeafModal {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(
            ofw_ui::Rect::new(0.0, 0.0, 80.0, 32.0),
            &mut *self.child,
            ev,
        )
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let size = Size::new(80.0, 32.0);
        let mut dialog =
            ofw_ui::A11yNode::new(self.id, ofw_ui::Role::Dialog, "Approve", b.bounds(size));
        dialog.states = ofw_ui::States::MODAL;
        let id = b.add_leaf(dialog);
        let _ = b.build_child(self.child.as_ref());
        Some(id)
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

#[test]
fn a_widget_whose_own_node_is_hidden_by_the_modal_gets_no_input() {
    let points = Rc::new(RefCell::new(Vec::new()));
    let probe = PointerProbe::new(NodeId::next(), Size::new(80.0, 32.0), points.clone());
    let modal = LeafModal {
        id: NodeId::next(),
        child: Box::new(probe),
    };
    let mut app = App::new(Box::new(modal), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(press(Point::new(10.0, 10.0)));
    assert!(
        points.borrow().is_empty(),
        "an inaccessible widget got the click"
    );
}

/// `declined_keys` mounts a `KeySpy` around the open card that `wrap` places, focuses the card and
/// presses keys the card declines. It returns the keys that reached the spy.
fn declined_keys(wrap: impl FnOnce(ModalCard) -> Box<dyn Widget>) -> Vec<Key> {
    let keys = Rc::new(RefCell::new(Vec::new()));
    let card = ModalCard::new(
        NodeId::next(),
        Rc::new(RefCell::new(true)),
        Rc::new(RefCell::new(0)),
    );
    let spy = KeySpy {
        id: NodeId::next(),
        keys: keys.clone(),
        child: wrap(card),
        size: Size::ZERO,
    };
    let mut app = App::new(Box::new(spy), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    app.handle(key_down(Key::Char('b')));
    app.handle(key_down(Key::Tab));
    assert!(app.focus().is_some(), "the card takes focus");
    app.handle(key_down(Key::Char('b')));
    app.handle(key_down(Key::Escape));
    keys.take()
}

#[test]
fn keys_a_modal_declines_never_bubble_to_its_ancestors() {
    let keys = declined_keys(|card| Box::new(Column::new().push(card)));
    assert!(keys.is_empty(), "keys reached {keys:?}");
}

#[test]
fn keys_a_modal_declines_never_reach_the_widget_right_above_it() {
    let keys = declined_keys(|card| Box::new(card));
    assert!(keys.is_empty(), "keys reached {keys:?}");
}

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn press(at: Point) -> Event {
    Event::MouseDown {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn release(at: Point) -> Event {
    Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    }
}

/// `Scene` stacks a background pointer probe above a card that turns modal while `open` is set.
struct Scene {
    app: App,
    points: Rc<RefCell<Vec<Point>>>,
    open: Rc<RefCell<bool>>,
    clicks: Rc<RefCell<usize>>,
}

fn probe_and_card(open: bool) -> Scene {
    let points = Rc::new(RefCell::new(Vec::new()));
    let open = Rc::new(RefCell::new(open));
    let clicks = Rc::new(RefCell::new(0));
    let root = Column::new()
        .push(PointerProbe::new(
            NodeId::next(),
            Size::new(80.0, 32.0),
            points.clone(),
        ))
        .push(ModalCard::new(NodeId::next(), open.clone(), clicks.clone()));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    Scene {
        app,
        points,
        open,
        clicks,
    }
}

#[test]
fn an_unfocused_escape_the_modal_declines_reaches_no_handler_around_it() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let button = TestButton::new(
        NodeId::next(),
        "Send",
        Size::new(80.0, 32.0),
        Rc::new(RefCell::new(0)),
    );
    let card = ModalCard::new(
        NodeId::next(),
        Rc::new(RefCell::new(true)),
        Rc::new(RefCell::new(0)),
    );
    let background = EscHandler::new(
        NodeId::next(),
        "background",
        true,
        log.clone(),
        Column::new().push(button).push(card),
    );
    let mut app = App::new(Box::new(background), Theme::light());
    app.resize(Size::new(240.0, 160.0), 1.0);
    app.handle(key_down(Key::Escape));
    assert!(log.borrow().is_empty(), "the background handler ran");
}

#[test]
fn clicks_outside_an_open_modal_never_reach_the_background() {
    let mut scene = probe_and_card(true);
    scene.app.handle(press(Point::new(10.0, 10.0)));
    assert!(
        scene.points.borrow().is_empty(),
        "the background widget got the click"
    );
    scene.app.handle(press(Point::new(10.0, 50.0)));
    assert_eq!(*scene.clicks.borrow(), 1);
}

#[test]
fn a_modal_that_opens_mid_drag_cuts_off_the_captured_background_widget() {
    let mut scene = probe_and_card(false);
    scene.app.handle(press(Point::new(10.0, 10.0)));
    assert_eq!(scene.points.borrow().len(), 1);

    *scene.open.borrow_mut() = true;
    let _ = scene.app.update_root(|_, _| ());
    scene.app.handle(Event::MouseMove {
        at: Point::new(20.0, 20.0),
        mods: Mods::NONE,
    });
    scene.app.handle(release(Point::new(20.0, 20.0)));
    assert_eq!(
        scene.points.borrow().len(),
        1,
        "the captured background widget got input"
    );
}
