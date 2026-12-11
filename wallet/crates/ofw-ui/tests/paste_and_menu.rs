//! These tests verify `Event::Paste` scrubbing on secure fields and `Event::MenuCommand` routing.

mod secret_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, TextInfo, Theme, Widget,
};
use secret_support::holds_secret;

const SECRET: &str = "hunter2";

struct PasteField {
    id: NodeId,
    text: String,
    hidden: Rc<RefCell<bool>>,
}

impl Widget for PasteField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::Paste(pasted) => self.text.push_str(pasted),
            Event::ImeReplace { range, text } => {
                let pre: String = self.text.chars().take(range.0).collect();
                let suf: String = self.text.chars().skip(range.1).collect();
                self.text = format!("{pre}{text}{suf}");
            }
            _ => return Handled::No,
        }
        cx.request_redraw(self);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = if *self.hidden.borrow() {
            Role::SecureTextField
        } else {
            Role::TextField
        };
        let mut node = A11yNode::new(self.id, role, "Password", b.bounds(Size::new(160.0, 32.0)));
        node.states = States::FOCUSABLE | States::EDITABLE;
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

#[test]
fn hiding_a_shown_password_scrubs_queued_paste_events() {
    let hidden = Rc::new(RefCell::new(false));
    let id = NodeId::next();
    let field = PasteField {
        id,
        text: String::new(),
        hidden: hidden.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    app.handle(Event::Paste(SECRET.into()));
    assert!(app.a11y_snapshot().to_json().contains(SECRET));
    *hidden.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    let snap = app.a11y_snapshot();
    assert!(!holds_secret(&snap, SECRET), "the pasted secret stayed");
    assert!(!snap.to_json().contains(SECRET));
}

#[test]
fn hiding_a_shown_password_scrubs_queued_ime_replace_events() {
    let hidden = Rc::new(RefCell::new(false));
    let id = NodeId::next();
    let field = PasteField {
        id,
        text: "abc".into(),
        hidden: hidden.clone(),
    };
    let mut app = App::new(Box::new(Column::new().push(field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    app.handle(Event::ImeReplace {
        range: (0, 3),
        text: SECRET.into(),
    });
    assert!(app.a11y_snapshot().to_json().contains(SECRET));
    *hidden.borrow_mut() = true;
    let _ = app.update_root(|_, _| ());
    let snap = app.a11y_snapshot();
    assert!(!holds_secret(&snap, SECRET), "the replace text stayed");
    assert!(!snap.to_json().contains(SECRET));
}

struct CmdRecorder {
    id: NodeId,
    label: &'static str,
    accept: u32,
    seen: Rc<RefCell<Vec<(&'static str, u32)>>>,
    child: Option<Box<dyn Widget>>,
}

impl Widget for CmdRecorder {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        if let Some(child) = &mut self.child {
            let _ = child.layout(cx, max);
        }
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::MenuCommand(cmd) = ev else {
            return Handled::No;
        };
        self.seen.borrow_mut().push((self.label, *cmd));
        if *cmd == self.accept {
            Handled::Yes
        } else {
            Handled::No
        }
    }
    fn focusable(&self) -> bool {
        self.child.is_none()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if let Some(child) = &self.child {
            return b.build_child(child.as_ref());
        }
        let mut node = A11yNode::new(
            self.id,
            Role::Button,
            "Item",
            b.bounds(Size::new(80.0, 32.0)),
        );
        node.states = States::FOCUSABLE;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.child.as_deref().into_iter().collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        match &mut self.child {
            Some(c) => {
                let r: &mut dyn Widget = c.as_mut();
                vec![r]
            }
            None => Vec::new(),
        }
    }
}

#[test]
fn menu_command_routes_to_focused_widget_and_bubbles_to_ancestor() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let leaf = CmdRecorder {
        id: NodeId::next(),
        label: "leaf",
        accept: 6,
        seen: seen.clone(),
        child: None,
    };
    let ancestor = CmdRecorder {
        id: NodeId::next(),
        label: "ancestor",
        accept: 7,
        seen: seen.clone(),
        child: Some(Box::new(leaf)),
    };
    let mut app = App::new(Box::new(ancestor), Theme::light());
    app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    app.handle(Event::MenuCommand(6));
    app.handle(Event::MenuCommand(7));
    assert_eq!(
        *seen.borrow(),
        vec![("leaf", 6), ("leaf", 7), ("ancestor", 7)]
    );
}

#[test]
fn handle_event_reports_whether_a_widget_consumed_the_event() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let leaf = CmdRecorder {
        id: NodeId::next(),
        label: "leaf",
        accept: 6,
        seen,
        child: None,
    };
    let mut app = App::new(Box::new(leaf), Theme::light());
    let _ = app.handle(Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(app.handle_event(Event::MenuCommand(6)).0, Handled::Yes);
    assert_eq!(app.handle_event(Event::MenuCommand(9)).0, Handled::No);
}
