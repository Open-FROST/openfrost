//! These tests verify the lock. A build that gives one id to two nodes publishes only a window
//! root. No secret is published, no clipboard write passes, and no input reaches a widget. The
//! next build that gives each node its own id ends the lock.

mod lock_support;
mod publisher_support;
mod script_support;
mod secret_support;

use std::cell::Cell;
use std::rc::Rc;

use lock_support::{assert_input_dropped, assert_locked};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11yValue, App, Column,
    Event, EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, Size, States, Theme,
    Widget,
};
use publisher_support::{node, queue_secret, writes_clipboard, PART_SIZE, SECRET};
use script_support::{script, secure, wrap, Script};
use secret_support::events_hold_secret;

/// `copy_when` publishes a plain group under `id` while `shown` holds.
fn copy_when(id: NodeId, shown: &Rc<Cell<bool>>) -> Script {
    let shown = shown.clone();
    script(move |b| shown.get().then(|| b.add_leaf(node(id, Role::Group, b))))
}

/// `secure_stop` is a secure field under `id` that declares `id` as its focus stop.
fn secure_stop(id: NodeId) -> Script {
    Script {
        id,
        stops: vec![id],
        ..script(move |b| Some(b.add_leaf(secure(id, &[], b))))
    }
}

/// `field_and_copy` mounts a secure field under its own id, then a copy of that id that shows
/// while the returned flag holds. It returns the app, the field's id, its queue and the flag.
fn field_and_copy() -> (App, NodeId, Script, Rc<Cell<bool>>) {
    let id = NodeId::next();
    let shown = Rc::new(Cell::new(false));
    let field = secure_stop(id);
    let probe = Script {
        queued: field.queued.clone(),
        ..script(|_| None)
    };
    let root = Column::new().push(field).push(copy_when(id, &shown));
    (App::new(Box::new(root), Theme::light()), id, probe, shown)
}

#[test]
fn ambiguous_build_ends_secure_focus_and_drops_the_fields_write() {
    let (mut app, id, field, shown) = field_and_copy();
    assert!(app.set_focus(Some(id)).0);
    assert!(!app.is_locked());

    shown.set(true);
    queue_secret(&field.queued);
    let fx = app.update_root(|_, _| ());
    assert!(!writes_clipboard(&fx), "the field's write passed");
    assert_locked(&app);
    assert_eq!(app.focus(), None, "the field kept focus");
    assert_input_dropped(&mut app, &[id]);
}

#[test]
fn lock_ends_on_the_next_build_that_gives_each_node_its_own_id() {
    let (mut app, id, _, shown) = field_and_copy();
    shown.set(true);
    let _ = app.update_root(|_, _| ());
    assert_locked(&app);

    shown.set(false);
    let _ = app.update_root(|_, _| ());
    assert!(!app.is_locked(), "the lock outlived the duplicate");
    assert!(app.set_focus(Some(id)).0, "the field took no focus");
    let snap = app.a11y_snapshot();
    let focused = snap.focus.and_then(|id| snap.node(id)).map(|n| n.role);
    assert_eq!(focused, Some(Role::SecureTextField));
}

#[test]
fn window_resize_while_locked_keeps_the_lock() {
    let (mut app, id, _, shown) = field_and_copy();
    shown.set(true);
    let _ = app.update_root(|_, _| ());
    let size = Size::new(400.0, 300.0);
    app.resize(size, 2.0);
    assert_locked(&app);
    let snap = app.a11y_snapshot();
    assert_eq!(
        snap.nodes[0].bounds.size(),
        size,
        "the root kept the old size"
    );
    assert_input_dropped(&mut app, &[id]);
}

#[test]
fn plain_nodes_that_share_an_id_lock_the_window() {
    let shown = Rc::new(Cell::new(true));
    let taken = NodeId::next();
    let first = copy_when(taken, &shown);
    let root = Column::new().push(first).push(copy_when(taken, &shown));
    let mut app = App::new(Box::new(root), Theme::light());
    assert_locked(&app);
    assert_input_dropped(&mut app, &[taken]);
}

/// `dialog` builds a modal dialog under `id`.
fn dialog(id: NodeId, b: &A11yBuilder) -> A11yNode {
    let mut modal = node(id, Role::Dialog, b);
    modal.states = States::MODAL;
    modal
}

/// `background` is a focusable button under `id` that writes the secret on every event.
fn background(id: NodeId) -> Script {
    Script {
        id,
        stops: vec![id],
        ..script(move |b| {
            let mut button = node(id, Role::Button, b);
            button.states = States::FOCUSABLE;
            button.actions.press = true;
            Some(b.add_leaf(button))
        })
    }
}

#[test]
fn background_button_on_a_modals_key_gets_no_input() {
    let mut id_map = NodeIdMap::new();
    let shared = id_map.id_for_key(A11yKey::widget("confirm"));
    let host = wrap(move |b| dialog(shared, b), Vec::new());
    let root = Column::new().push(host).push(background(shared));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert_locked(&app);
    assert_input_dropped(&mut app, &[shared]);
}

#[test]
fn modal_pin_and_background_button_on_one_key_get_no_input() {
    let key = A11yKey::widget("pin");
    let mut id_map = NodeIdMap::new();
    let k = id_map.id_for_key(key.clone());
    let pin = script(move |b| {
        let modal = dialog(b.id_for_key(key.clone()), b);
        Some(b.with_node(modal, |b| {
            let field = b.id_for_key(key.clone());
            b.add_leaf(secure(field, &[], b));
        }))
    });
    let root = Column::new().push(pin).push(background(k));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), id_map);
    assert_locked(&app);
    assert_input_dropped(&mut app, &[k]);
}

/// `typist` is a focusable secure field under `id` that owns an echo under `echo`. The echo's name
/// shows the secret while `text` holds. A test queues the echo's text event on its `events`.
fn typist(id: NodeId, echo: NodeId, text: &Rc<Cell<bool>>) -> Script {
    let typed = text.clone();
    Script {
        id,
        stops: vec![id],
        ..script(move |b| {
            let field = b.add_leaf(secure(id, &[echo], b));
            let name = if typed.get() { SECRET } else { "" };
            b.add_leaf(A11yNode::new(echo, Role::Text, name, b.bounds(PART_SIZE)));
            Some(field)
        })
    }
}

#[test]
fn modal_whose_fields_echo_takes_its_id_publishes_no_typed_text() {
    let (shared, field) = (NodeId::next(), NodeId::next());
    let typed = Rc::new(Cell::new(true));
    let inner = typist(field, shared, &typed);
    let echoed = inner.events.clone();
    let host = wrap(move |b| dialog(shared, b), vec![Box::new(inner)]);
    let mut app = App::new(Box::new(host), Theme::light());
    assert_locked(&app);
    assert!(!app.set_focus(Some(field)).0, "the field took focus");
    assert_input_dropped(&mut app, &[field, shared]);
    let inserted = SECRET.into();
    let (id, range) = (shared, (0, 0));
    echoed.borrow_mut().push(A11yEvent::TextChanged {
        id,
        range,
        inserted,
    });
    let _ = app.update_root(|_, _| ());
    assert_locked(&app);
    let events = app.take_a11y_events();
    assert!(
        !events_hold_secret(&events, SECRET),
        "a text event kept the secret"
    );
}

/// `Speaker` is a focusable plain text field under `id`. It emits a text event for what the user
/// types and doesn't change its node.
struct Speaker {
    id: NodeId,
}

impl Widget for Speaker {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Text(typed) = ev else {
            return Handled::No;
        };
        let inserted = typed.clone();
        let (id, range) = (self.id, (0, 0));
        let ev = A11yEvent::TextChanged {
            id,
            range,
            inserted,
        };
        cx.emit_a11y(self, ev);
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::TextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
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

#[test]
fn text_event_queued_before_a_lock_is_scrubbed() {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let shown = Rc::new(Cell::new(false));
    let root = Column::new()
        .push(Speaker { id: echo })
        .push(copy_when(echo, &shown))
        .push(secure_stop(id));
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(echo)).0);
    let _ = app.handle(Event::Text(SECRET.into()));

    shown.set(true);
    let _ = app.update_root(|_, _| ());
    assert_locked(&app);
    let events = app.take_a11y_events();
    assert!(
        !events_hold_secret(&events, SECRET),
        "the queued text event survived"
    );
}

#[test]
fn snapshot_carries_the_lock_even_when_its_tree_looks_the_same() {
    let shown = Rc::new(Cell::new(false));
    let taken = NodeId::next();
    let root = Column::new()
        .push(copy_when(taken, &shown))
        .push(copy_when(taken, &shown));
    let mut app = App::new(Box::new(root), Theme::light());
    let empty = app.a11y_snapshot();
    assert!(!empty.locked);

    shown.set(true);
    let _ = app.update_root(|_, _| ());
    assert_locked(&app);
    let locked = app.a11y_snapshot();
    assert_eq!(locked.nodes, empty.nodes, "the locked tree differs");
    assert!(locked.locked, "the snapshot doesn't say it is locked");

    shown.set(false);
    let _ = app.update_root(|_, _| ());
    assert!(!app.is_locked() && !app.a11y_snapshot().locked);
}
