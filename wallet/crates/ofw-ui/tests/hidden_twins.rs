//! These tests verify that `dispatch_child` hands an event only to a child the calling widget
//! lists in `children()`. A container that hides a twin of a listed child, on the same id, and
//! forwards events to the twin by mistake hands it nothing. The twin can't click behind a modal,
//! write to the clipboard, or hear a key typed into a secure field.

mod publisher_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, Announcement, App, AppEffect, Event, EventCx,
    Handled, Key, LayoutCx, Mods, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States,
    Theme, Widget,
};
use publisher_support::{node, writes_clipboard, PART_SIZE, SECRET};

/// `Scene` names what a `Deck` publishes around the twin it lists.
#[derive(Clone, Copy)]
enum Scene {
    /// The deck publishes an open modal dialog and places a plain twin inside it.
    Modal,
    /// The deck publishes nothing and lists a plain twin.
    Plain,
    /// The deck publishes a group, places a secure twin inside it and declares the twin's field as
    /// its own focus stop.
    SecureStop,
}

/// `Twin` publishes a focusable button under its id, or a secure field when `secure`. Each event
/// it hears it counts, and it then writes `SECRET` to the clipboard and announces the event.
struct Twin {
    id: NodeId,
    secure: bool,
    heard: Rc<Cell<usize>>,
}

/// `Deck` lists `shown` and hides `hidden`, which answers the same id. By mistake it forwards
/// every event to `hidden`.
struct Deck {
    id: NodeId,
    scene: Scene,
    shown: Twin,
    hidden: Twin,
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

impl Widget for Twin {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.set(self.heard.get() + 1);
        cx.set_clipboard(self, SECRET.into());
        let said = match ev {
            Event::Key {
                key: Key::Char(c), ..
            } => c.to_string(),
            _ => "an event".into(),
        };
        cx.announce(self, Announcement::polite(said));
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = if self.secure {
            Role::SecureTextField
        } else {
            Role::Button
        };
        let mut twin = node(self.id, role, b);
        twin.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(twin))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Widget for Deck {
    widget_body!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::from_origin_size(Point::ZERO, PART_SIZE);
        cx.dispatch_child(rect, &mut self.hidden, ev)
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        match self.scene {
            Scene::SecureStop => vec![self.shown.id],
            Scene::Modal | Scene::Plain => Vec::new(),
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut around = match self.scene {
            Scene::Modal => node(self.id, Role::Dialog, b),
            Scene::SecureStop => node(self.id, Role::Group, b),
            Scene::Plain => return None,
        };
        if let Scene::Modal = self.scene {
            around.states = States::MODAL;
        }
        Some(b.with_node(around, |b| {
            let _ = b.build_child(&self.shown);
        }))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.shown]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.shown]
    }
}

/// `deck` mounts a deck for `scene` and gives the app, the shared id and what the hidden twin
/// heard.
fn deck(scene: Scene) -> (App, NodeId, Rc<Cell<usize>>) {
    let id = NodeId::next();
    let secure = matches!(scene, Scene::SecureStop);
    let twin = |heard: &Rc<Cell<usize>>| Twin {
        id,
        secure,
        heard: heard.clone(),
    };
    let (shown, hidden) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let deck = Deck {
        id: NodeId::next(),
        scene,
        shown: twin(&shown),
        hidden: twin(&hidden),
    };
    let mut app = App::new(Box::new(deck), Theme::light());
    app.resize(Size::new(200.0, 120.0), 1.0);
    (app, id, hidden)
}

/// `click` presses the mouse inside the deck's twin.
fn click() -> Event {
    Event::MouseDown {
        at: Point::new(10.0, 10.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

/// `assert_deaf` checks that the hidden twin heard nothing and that nothing it would do passed.
fn assert_deaf(heard: &Rc<Cell<usize>>, effects: &[AppEffect]) {
    assert_eq!(heard.get(), 0, "the hidden twin heard an event");
    assert!(
        !writes_clipboard(effects),
        "the hidden twin wrote the clipboard"
    );
    let announces = |fx: &AppEffect| matches!(fx, AppEffect::Announce(_));
    assert!(!effects.iter().any(announces), "the hidden twin announced");
}

#[test]
fn a_hidden_twin_of_a_modal_dialogs_content_hears_no_click() {
    let (mut app, _, heard) = deck(Scene::Modal);
    let effects = app.handle(click());
    assert_deaf(&heard, &effects);
}

#[test]
fn a_hidden_twin_of_a_plain_button_writes_nothing_on_a_click() {
    let (mut app, _, heard) = deck(Scene::Plain);
    let effects = app.handle(click());
    assert_deaf(&heard, &effects);
}

#[test]
fn a_hidden_twin_of_a_secure_field_hears_no_key_typed_into_it() {
    let (mut app, id, heard) = deck(Scene::SecureStop);
    assert!(app.set_focus(Some(id)).0, "the deck took no focus");
    let effects = app.handle(Event::Key {
        key: Key::Char('s'),
        mods: Mods::NONE,
        down: true,
    });
    assert_deaf(&heard, &effects);
}
