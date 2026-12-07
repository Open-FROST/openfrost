//! These tests verify how an open modal matches widgets to its nodes. A widget is inside the modal
//! when the node its id resolves to lies in the modal. Two widgets whose ids resolve to one live
//! id lock the window, because nothing can tell them apart. One ignored test records a known
//! limit that Task 7b removes.

mod publisher_support;
mod script_support;
mod secret_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, MouseButton, NodeId, NodeIdMap, PaintCx, Point, Rect, Role, Size, States,
    Theme, Widget,
};
use publisher_support::{node, PART_SIZE};
use script_support::{script, Script};

/// `Lurker` records every event that reaches it. It publishes a button under the id `key` maps to,
/// or no node without a key.
struct Lurker {
    id: NodeId,
    key: Option<A11yKey>,
    heard: Rc<RefCell<Vec<Event>>>,
}

impl Widget for Lurker {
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
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let id = b.id_for_key(self.key.clone()?);
        Some(b.add_leaf(node(id, Role::Button, b)))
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

/// `Overlay` publishes a modal dialog under its own id and builds its background pane beside the
/// dialog, so the pane sits below the modal's widget but outside the modal node.
struct Overlay {
    id: NodeId,
    pane: Lurker,
}

impl Widget for Overlay {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.pane.layout(cx, max)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(Rect::new(0.0, 0.0, 120.0, 32.0), &mut self.pane, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut dialog = node(self.id, Role::Dialog, b);
        dialog.states = States::MODAL;
        let id = b.add_leaf(dialog);
        let _ = b.build_child(&self.pane);
        Some(id)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.pane]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.pane]
    }
}

/// `keyed_modal` publishes a modal dialog under the id `key` maps to now.
fn keyed_modal(key: A11yKey) -> Script {
    script(move |b| {
        let mut dialog = node(b.id_for_key(key.clone()), Role::Dialog, b);
        dialog.states = States::MODAL;
        Some(b.add_leaf(dialog))
    })
}

/// `inputs` lists a click on the first row, Escape, a typed key and typed text.
fn inputs() -> Vec<Event> {
    let mods = Mods::NONE;
    let key = |key| Event::Key {
        key,
        mods,
        down: true,
    };
    let press = Event::MouseDown {
        at: Point::new(10.0, 10.0),
        button: MouseButton::Left,
        mods,
        clicks: 1,
    };
    vec![
        press,
        key(Key::Escape),
        key(Key::Char('b')),
        Event::Text("b".into()),
    ]
}

/// `assert_deaf` sends each kind of input to `app`, and `target` an accessibility command, and
/// checks that the lurker heard none of it. `locked` tells whether the window must be locked.
fn assert_deaf(app: &mut App, target: NodeId, heard: &Rc<RefCell<Vec<Event>>>, locked: bool) {
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert_eq!(app.is_locked(), locked, "the lock is wrong");
    for ev in inputs() {
        let _ = app.handle(ev);
    }
    let _ = app.deliver_to(target, Event::MenuCommand(1));
    assert!(
        heard.borrow().is_empty(),
        "the lurker heard {:?}",
        heard.borrow()
    );
}

/// `lurker` returns a widget under `id` that publishes no node, and the record of what it heard.
fn lurker(id: NodeId) -> (Lurker, Rc<RefCell<Vec<Event>>>) {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let lurker = Lurker {
        id,
        key: None,
        heard: heard.clone(),
    };
    (lurker, heard)
}

// Task 7b removes this limit. The pane's own id resolves to no node, so the modal can't hide it,
// and the pane inherits the overlay's place inside the modal.
#[test]
#[ignore = "known limit until Task 7b: a modal host that also holds the background"]
fn background_pane_of_a_host_that_publishes_the_modal_gets_no_input() {
    let key = A11yKey::widget("send");
    let (mut pane, heard) = lurker(NodeId::next());
    pane.key = Some(key.clone());
    let overlay = Overlay {
        id: NodeId::next(),
        pane,
    };
    let mut app = App::new(Box::new(overlay), Theme::light());
    let button = app.id_for_key(key);
    let hidden = app.a11y_snapshot().node(button).map(|n| n.states);
    assert!(hidden.is_some_and(|states| states.contains(States::INACCESSIBLE)));
    assert_deaf(&mut app, button, &heard, false);
}

#[test]
fn background_widget_on_a_retired_id_of_the_modals_key_locks_the_window() {
    let key = A11yKey::widget("pin");
    let mut id_map = NodeIdMap::new();
    let first = id_map.id_for_key(key.clone());
    let shown = Script {
        id: first,
        ..keyed_modal(key.clone())
    };
    let mut app = App::with_id_map(Box::new(shown), Theme::light(), id_map);
    let _ = app.set_root(Box::new(Column::new()));
    let live = app.id_for_key(key.clone());
    assert_ne!(live, first, "the key kept its retired id");

    let (lurker, heard) = lurker(first);
    let modal = Script {
        id: live,
        ..keyed_modal(key)
    };
    let _ = app.set_root(Box::new(Column::new().push(lurker).push(modal)));
    assert_deaf(&mut app, live, &heard, true);
}

#[test]
fn background_widget_on_the_modal_publishers_id_locks_the_window() {
    let modal = keyed_modal(A11yKey::widget("pin"));
    let (lurker, heard) = lurker(modal.id);
    let target = modal.id;
    let root = Column::new().push(lurker).push(modal);
    let mut app = App::new(Box::new(root), Theme::light());
    assert_deaf(&mut app, target, &heard, true);
}

#[test]
fn widgets_on_different_keys_keep_the_window_unlocked() {
    let mut id_map = NodeIdMap::new();
    let quiet = id_map.id_for_key(A11yKey::widget("quiet"));
    let shown = id_map.id_for_key(A11yKey::widget("shown"));
    let (lurker, _) = lurker(quiet);
    let button = Script {
        id: shown,
        ..script(move |b| Some(b.add_leaf(node(shown, Role::Button, b))))
    };
    let root = Column::new().push(lurker).push(button);
    let app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert!(!app.is_locked(), "two keys locked the window");
    assert!(app.a11y_snapshot().node(shown).is_some());
}

#[test]
fn widgets_that_meet_on_the_id_their_key_takes_back_during_the_build_lock_the_window() {
    let key = A11yKey::widget("pin");
    let mut id_map = NodeIdMap::new();
    let first = id_map.id_for_key(key.clone());
    let shown = |id| -> Box<dyn Widget> {
        Box::new(Script {
            id,
            ..keyed_modal(key.clone())
        })
    };
    let mut app = App::with_id_map(shown(first), Theme::light(), id_map);
    let _ = app.set_root(Box::new(Column::new()));
    let second = app.id_for_key(key.clone());
    let _ = app.set_root(shown(second));
    let _ = app.set_root(Box::new(Column::new()));
    app.release_destroyed_a11y(&[first]);

    // Before the build the two cached ids differ. The build gives the key `first` back, and
    // `second` then resolves to it too.
    let (cached_first, heard) = lurker(first);
    let (cached_second, _) = lurker(second);
    let root = Column::new()
        .push(cached_first)
        .push(cached_second)
        .push(keyed_modal(key));
    let _ = app.set_root(Box::new(root));
    assert_eq!(app.id_map().lookup(&A11yKey::widget("pin")), Some(first));
    assert_deaf(&mut app, first, &heard, true);
}
