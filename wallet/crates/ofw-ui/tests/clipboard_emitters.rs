//! These tests verify that a clipboard write is dropped when any widget on its emitter chain was
//! secure. Such a widget published a secure field or a node the seal hides, before or after the
//! event or update.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const SECRET: &str = "correct horse battery staple";
const PART_SIZE: Size = Size::new(120.0, 32.0);

type Shared<T> = Rc<RefCell<T>>;

/// `Part` publishes one node with a shared role around the nodes of its children, and may publish
/// one more focus stop inside that node. A leaking part handles every event by writing `SECRET`
/// to the clipboard, and every part drains the effects queued on it.
struct Part {
    id: NodeId,
    role: Shared<Role>,
    stop: Option<(NodeId, Role)>,
    leaks: bool,
    queued: Shared<Vec<AppEffect>>,
    children: Vec<Part>,
}

impl Part {
    fn new(role: Role) -> Part {
        Part {
            id: NodeId::next(),
            role: Rc::new(RefCell::new(role)),
            stop: None,
            leaks: false,
            queued: Rc::new(RefCell::new(Vec::new())),
            children: Vec::new(),
        }
    }

    fn leaking(self) -> Part {
        Part {
            leaks: true,
            ..self
        }
    }

    fn with_stop(self, stop: NodeId, role: Role) -> Part {
        Part {
            stop: Some((stop, role)),
            ..self
        }
    }

    fn with_child(mut self, child: Part) -> Part {
        self.children.push(child);
        self
    }
}

fn queue_secret(queued: &Shared<Vec<AppEffect>>) {
    queued
        .borrow_mut()
        .push(AppEffect::Clipboard(SECRET.into()));
}

fn is_field(role: Role) -> bool {
    matches!(role, Role::TextField | Role::SecureTextField)
}

fn focusable_node(id: NodeId, role: Role, b: &A11yBuilder) -> A11yNode {
    let mut node = A11yNode::new(id, role, "Part", b.bounds(PART_SIZE));
    if is_field(role) {
        node.states = States::FOCUSABLE | States::EDITABLE;
    }
    node
}

impl Widget for Part {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        if !self.leaks {
            return Handled::No;
        }
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        match self.stop {
            Some((stop, _)) => vec![stop],
            None if is_field(*self.role.borrow()) => vec![self.id],
            None => Vec::new(),
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = focusable_node(self.id, *self.role.borrow(), b);
        Some(b.with_node(node, |b| {
            if let Some((stop, role)) = self.stop {
                let _ = b.add_leaf(focusable_node(stop, role, b));
            }
            for child in &self.children {
                let _ = b.build_child(child);
            }
        }))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(|c| c as &dyn Widget).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children
            .iter_mut()
            .map(|c| c as &mut dyn Widget)
            .collect()
    }
}

fn focused_app(parts: Vec<Part>, focus: NodeId) -> App {
    let mut col = Column::new();
    for part in parts {
        col = col.push(part);
    }
    let mut app = App::new(Box::new(col), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app
}

fn writes_clipboard(effects: &[AppEffect]) -> bool {
    effects
        .iter()
        .any(|fx| matches!(fx, AppEffect::Clipboard(_)))
}

fn escape() -> Event {
    Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn escape_walk_from_a_sealed_child_cannot_write_the_clipboard() {
    let plain = Part::new(Role::TextField);
    let echo = Part::new(Role::Text).leaking();
    let secure = Part::new(Role::SecureTextField).with_child(echo);
    let plain_id = plain.id;
    let mut app = focused_app(vec![plain, secure], plain_id);

    let fx = app.handle(escape());
    assert!(!writes_clipboard(&fx));
}

/// `stop_widget` builds C1's widget: a plain group node holding one secure focus stop.
fn stop_widget() -> (Part, NodeId) {
    let stop = NodeId::next();
    let group = Part::new(Role::Group)
        .with_stop(stop, Role::SecureTextField)
        .leaking();
    (group, stop)
}

#[test]
fn secure_focus_stop_under_a_plain_node_cannot_write_through_deliver_to() {
    let plain = Part::new(Role::TextField);
    let (group, stop) = stop_widget();
    let plain_id = plain.id;
    let mut app = focused_app(vec![plain, group], plain_id);

    let (handled, fx) = app.deliver_to(stop, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn secure_focus_stop_under_a_plain_node_cannot_write_from_its_queue() {
    let plain = Part::new(Role::TextField);
    let (group, _) = stop_widget();
    let queued = group.queued.clone();
    let plain_id = plain.id;
    let mut app = focused_app(vec![plain, group], plain_id);

    queue_secret(&queued);
    let fx = app.update_root(|_, _| ());
    assert!(!writes_clipboard(&fx));
}

#[test]
fn aliased_secure_field_whose_alias_retires_in_the_update_cannot_write() {
    let plain = Part::new(Role::TextField);
    let secure = Part::new(Role::SecureTextField);
    let (plain_id, raw, role, queued) = (
        plain.id,
        secure.id,
        secure.role.clone(),
        secure.queued.clone(),
    );
    let mut app = focused_app(vec![plain, secure], plain_id);
    let _ = app.update_root(|_, id_map| assert!(id_map.retire(raw)));
    let alias = app
        .a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.role == Role::SecureTextField)
        .map(|n| n.id)
        .expect("the secure field returns under an alias");
    assert_ne!(alias, raw);

    let fx = app.update_root(|_, id_map| {
        assert!(id_map.retire(alias));
        *role.borrow_mut() = Role::TextField;
        queue_secret(&queued);
    });
    assert!(!writes_clipboard(&fx));
}

#[test]
fn plain_widget_beside_a_secure_field_still_writes() {
    let plain = Part::new(Role::TextField).leaking();
    let secure = Part::new(Role::SecureTextField);
    let (plain_id, queued) = (plain.id, plain.queued.clone());
    let mut app = focused_app(vec![plain, secure], plain_id);

    queue_secret(&queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));
    let (handled, fx) = app.deliver_to(plain_id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(writes_clipboard(&fx));
    assert!(writes_clipboard(&app.handle(Event::Paste("x".into()))));
}
