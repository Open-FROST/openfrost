//! These tests verify that a widget is inside an open modal only through what it published. A
//! background widget whose id is the key the modal's node was built on stays outside the modal.

mod publisher_support;
mod script_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, MouseButton, NodeId, NodeIdMap, PaintCx, Point, Role, Size, States, Theme,
    Widget,
};
use publisher_support::{node, PART_SIZE};
use script_support::{script, Script};

/// `Lurker` publishes no node and records every event that reaches it.
struct Lurker {
    id: NodeId,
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
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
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
/// checks that the lurker heard none of it.
fn assert_deaf(app: &mut App, target: NodeId, heard: &Rc<RefCell<Vec<Event>>>) {
    app.resize(Size::new(200.0, 120.0), 1.0);
    assert!(!app.is_locked(), "the build was ambiguous");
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
        heard: heard.clone(),
    };
    (lurker, heard)
}

#[test]
fn background_widget_on_the_key_of_a_modal_node_it_did_not_publish_gets_no_input() {
    let key = A11yKey::widget("pin");
    let mut id_map = NodeIdMap::new();
    let k = id_map.id_for_key(key.clone());
    let (lurker, heard) = lurker(k);
    let root = Column::new().push(lurker).push(keyed_modal(key));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert_deaf(&mut app, k, &heard);
}

#[test]
fn background_widget_on_a_retired_id_of_the_modals_key_gets_no_input() {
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
    assert_deaf(&mut app, live, &heard);
}
