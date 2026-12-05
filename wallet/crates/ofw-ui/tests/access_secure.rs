//! These tests hold the rule that a secure text field's contents never reach the accessibility
//! tree or its events, even from a widget that tries to publish them.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Rect, Role, Size, States, TextInfo, Theme, Widget,
};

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
        let Event::Text(typed) = ev else {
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

fn assert_no_leak(app: &mut App) {
    let snap = app.a11y_snapshot();
    assert!(!leaks(&snap), "the password stayed in {:?}", snap.events);
    assert!(!format!("{:?}", app.take_a11y_events()).contains(SECRET));
}

#[test]
fn hiding_a_shown_password_drops_its_text_from_pending_events() {
    let (mut app, hidden, _) = showable_password();
    app.handle(Event::Text(SECRET.into()));
    *hidden.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    assert_no_leak(&mut app);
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
    assert_no_leak(&mut app);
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
        let Event::Text(typed) = ev else {
            return Handled::No;
        };
        let at = self.text.chars().count();
        self.text.push_str(typed);
        cx.emit_a11y(A11yEvent::TextChanged {
            id: self.id,
            range: (at, at),
            inserted: typed.clone(),
        });
        cx.emit_a11y(A11yEvent::CaretChanged {
            id: self.id,
            caret: self.text.chars().count(),
        });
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
        node.value = Some(A11yValue::Text(self.text.clone()));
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
    format!("{snap:?}").contains(SECRET) || snap.to_json().contains(SECRET)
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

/// `EchoingPassword` hides a secure field's contents but echoes them into a text child, the way a
/// careless widget could.
struct EchoingPassword {
    id: NodeId,
    echo: NodeId,
    text: String,
}

impl Widget for EchoingPassword {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Text(typed) = ev else {
            return Handled::No;
        };
        self.text.push_str(typed);
        cx.emit_a11y(A11yEvent::TextChanged {
            id: self.echo,
            range: (0, 0),
            inserted: typed.clone(),
        });
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 32.0));
        let field = A11yNode::new(self.id, Role::SecureTextField, "Device password", bounds);
        let mut echo = A11yNode::new(self.echo, Role::Text, self.text.clone(), bounds);
        echo.text = Some(TextInfo {
            value: self.text.clone(),
            ..TextInfo::default()
        });
        Some(b.with_node(field, |b| {
            b.add_leaf(echo);
        }))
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

#[test]
fn a_secure_field_publishes_as_a_leaf_without_the_children_that_echo_it() {
    let (id, echo) = (NodeId::next(), NodeId::next());
    let field = EchoingPassword {
        id,
        echo,
        text: String::new(),
    };
    let mut app = App::new(Box::new(field), Theme::light());
    app.handle(Event::Text(SECRET.into()));
    let snap = app.a11y_snapshot();
    let node = snap.node(id).expect("the field stays in the tree");
    assert!(
        node.children.is_empty(),
        "the field kept {:?}",
        node.children
    );
    assert!(snap.node(echo).is_none(), "the echo stayed in the tree");
    assert!(!leaks(&snap), "plaintext reached the snapshot");
    snap.validate().expect("published snapshot validates");
    let events = app.take_a11y_events();
    let echoed = |ev: &A11yEvent| matches!(ev, A11yEvent::TextChanged { .. });
    assert!(!events.iter().any(echoed), "the echo's text event stayed");
}

#[test]
fn validation_rejects_a_secure_field_with_children() {
    let id = NodeId::next();
    let mut snap = secure_field_snapshot(id);
    let mut echo = A11yNode::new(NodeId::next(), Role::Text, "", snap.nodes[1].bounds);
    echo.parent = Some(id);
    snap.nodes[1].children.push(echo.id);
    snap.nodes.push(echo);
    assert!(
        snap.validate().is_err(),
        "a secure field with a child passed"
    );
}

/// `ReadOnlyPassword` shows a stored password it never lets anyone edit, and records each action
/// that reaches it.
struct ReadOnlyPassword {
    id: NodeId,
    seen: std::rc::Rc<std::cell::RefCell<Vec<A11yAction>>>,
}

impl Widget for ReadOnlyPassword {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 32.0));
        let mut node = A11yNode::new(self.id, Role::SecureTextField, "Device password", bounds);
        node.states = States::READ_ONLY;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        self.seen.borrow_mut().push(a);
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

#[test]
fn a_read_only_secure_field_takes_caret_and_selection_moves_but_no_text() {
    let id = NodeId::next();
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let field = ReadOnlyPassword {
        id,
        seen: seen.clone(),
    };
    let mut app = App::new(Box::new(field), Theme::light());
    let mut perform = |action| app.perform_a11y(id, action, None).0;
    let caret = perform(A11yAction::SetCaret(1));
    let selection = perform(A11yAction::SetSelection(0, 1));
    let insert = perform(A11yAction::InsertText {
        at: 0,
        text: "x".into(),
    });
    assert_eq!(
        (caret, selection, insert),
        (
            A11yResult::Handled,
            A11yResult::Handled,
            A11yResult::Rejected
        )
    );
    let moves = [A11yAction::SetCaret(1), A11yAction::SetSelection(0, 1)];
    assert_eq!(*seen.borrow(), moves, "the widget got the wrong actions");
}
