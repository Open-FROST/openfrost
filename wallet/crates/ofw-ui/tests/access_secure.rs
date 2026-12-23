//! These tests hold the rule that a secure text field's contents never reach the accessibility
//! tree or its events, even from a widget that tries to publish them.

mod secret_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Rect, Relations, Role, Size, States, TextInfo,
    Theme, Widget,
};
use secret_support::holds_secret;

const SECRET: &str = "hunter2";

/// `ShowablePassword` is a field whose show-password toggle turns it from a plain text field into
/// a secure one. While `shown` is false it publishes no node at all.
struct ShowablePassword {
    id: NodeId,
    text: String,
    hidden: std::rc::Rc<std::cell::RefCell<bool>>,
    shown: std::rc::Rc<std::cell::RefCell<bool>>,
}

impl Widget for ShowablePassword {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        let (Event::Text(typed) | Event::Paste(typed)) = ev else {
            return Handled::No;
        };
        self.text.push_str(typed);
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !*self.shown.borrow() {
            return None;
        }
        let role = if *self.hidden.borrow() {
            Role::SecureTextField
        } else {
            Role::TextField
        };
        let mut node = A11yNode::new(
            self.id,
            role,
            "Device password",
            b.bounds(Size::new(160.0, 32.0)),
        );
        node.text = Some(TextInfo {
            value: self.text.clone(),
            caret: self.text.chars().count(),
            ..TextInfo::default()
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

type Flag = std::rc::Rc<std::cell::RefCell<bool>>;

fn showable_password() -> (App, Flag, Flag) {
    let flag = |on| std::rc::Rc::new(std::cell::RefCell::new(on));
    let (hidden, shown) = (flag(false), flag(true));
    let field = ShowablePassword {
        id: NodeId::next(),
        text: String::new(),
        hidden: hidden.clone(),
        shown: shown.clone(),
    };
    (App::new(Box::new(field), Theme::light()), hidden, shown)
}

/// `assert_no_leak` checks the published snapshot. Its JSON carries the pending events, so a text
/// event that kept the password shows there.
fn assert_no_leak(app: &App) {
    let snap = app.a11y_snapshot();
    assert!(!leaks(&snap), "the password stayed in the pending events");
}

#[test]
fn hiding_a_shown_password_drops_its_text_from_pending_events() {
    let (mut app, hidden, _) = showable_password();
    app.handle(Event::Text(SECRET.into()));
    *hidden.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    assert_no_leak(&app);
}

#[test]
fn a_password_field_that_returns_secure_under_an_alias_drops_its_old_text() {
    let (mut app, hidden, shown) = showable_password();
    app.handle(Event::Text(SECRET.into()));
    *shown.borrow_mut() = false;
    let _ = app.update_root(|_, _| ());
    *shown.borrow_mut() = true;
    *hidden.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    assert_no_leak(&app);
}

/// `LeakyPasswordField` publishes its plaintext the way a careless secure field could.
struct LeakyPasswordField {
    id: NodeId,
    text: String,
}

impl Widget for LeakyPasswordField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let (Event::Text(typed) | Event::Paste(typed)) = ev else {
            return Handled::No;
        };
        let at = self.text.chars().count();
        self.text.push_str(typed);
        cx.emit_a11y(
            self,
            A11yEvent::TextChanged {
                id: self.id,
                range: (at, at),
                inserted: typed.clone(),
            },
        );
        cx.emit_a11y(
            self,
            A11yEvent::CaretChanged {
                id: self.id,
                caret: self.text.chars().count(),
            },
        );
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::SecureTextField,
            "Device password",
            b.bounds(Size::new(160.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.actions.focus = true;
        node.value = Some(A11yValue::Text(self.text.clone().into()));
        node.text = Some(TextInfo {
            value: self.text.clone(),
            caret: self.text.chars().count(),
            ..TextInfo::default()
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn leaks(snap: &A11ySnapshot) -> bool {
    holds_secret(snap, SECRET) || snap.to_json().contains(SECRET)
}

#[test]
fn a_secure_field_publishes_no_value_text_or_typed_characters() {
    let id = NodeId::next();
    let field = LeakyPasswordField {
        id,
        text: String::new(),
    };
    let mut app = App::new(Box::new(field), Theme::light());
    app.handle(Event::Text(SECRET.into()));
    let snap = app.a11y_snapshot();
    let node = snap.node(id).expect("the field stays in the tree");
    assert_eq!((&node.value, &node.text), (&None, &None));
    assert!(!leaks(&snap), "plaintext reached the snapshot");
    assert!(snap
        .events
        .contains(&A11yEvent::CaretChanged { id, caret: 7 }));
    snap.validate().expect("published snapshot validates");
}

/// `secure_field_snapshot` builds a window that holds one empty secure field with the id `id`.
fn secure_field_snapshot(id: NodeId) -> A11ySnapshot {
    let rect = Rect::new(0.0, 0.0, 160.0, 32.0);
    let mut window = A11yNode::new(NodeId::next(), Role::Window, "Wallet", rect);
    window.children.push(id);
    let mut field = A11yNode::new(id, Role::SecureTextField, "Device password", rect);
    field.parent = Some(window.id);
    A11ySnapshot {
        revision: 1,
        root: window.id,
        nodes: vec![window, field],
        focus: None,
        active_descendant: None,
        events: Vec::new(),
        locked: false,
    }
}

#[test]
fn validation_rejects_a_secure_field_that_carries_its_contents() {
    let base = secure_field_snapshot(NodeId::next());
    base.validate().expect("an empty secure field is valid");

    let mut with_value = base.clone();
    with_value.nodes[1].value = Some(A11yValue::Text(SECRET.into()));
    assert!(with_value.validate().is_err());

    let mut with_text = base;
    with_text.nodes[1].text = Some(TextInfo {
        value: SECRET.into(),
        ..TextInfo::default()
    });
    assert!(with_text.validate().is_err());
}

#[path = "access_secure/relations.rs"]
mod relations;
