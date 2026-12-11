//! These tests verify that character keys and the space bar without Cmd or Ctrl, text, paste and
//! IME events stop at a focused `SecureTextField` without bubbling to ancestors. Shortcuts and
//! navigation keys still bubble and move focus.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

struct RecordingParent {
    id: NodeId,
    seen: Rc<RefCell<Vec<Event>>>,
    children: Vec<Box<dyn Widget>>,
}

impl RecordingParent {
    fn new(children: Vec<Box<dyn Widget>>) -> (RecordingParent, Rc<RefCell<Vec<Event>>>) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let parent = RecordingParent {
            id: NodeId::next(),
            seen: seen.clone(),
            children,
        };
        (parent, seen)
    }
}

impl Widget for RecordingParent {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        for child in &mut self.children {
            let _ = child.layout(cx, max);
        }
        Size::new(240.0, 80.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.seen.borrow_mut().push(ev.clone());
        match ev {
            Event::Key {
                key: Key::Char(_) | Key::Space,
                ..
            } => Handled::Yes,
            _ => Handled::No,
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = A11yNode::new(
            self.id,
            Role::Group,
            "Parent",
            b.bounds(Size::new(240.0, 80.0)),
        );
        Some(b.with_node(node, |b| {
            for child in &self.children {
                let _ = b.build_child(child.as_ref());
            }
        }))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(Box::as_ref).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children
            .iter_mut()
            .map(|c| -> &mut dyn Widget { c.as_mut() })
            .collect()
    }
}

struct SecureLeaf {
    id: NodeId,
    role: Role,
    accept_text: bool,
    typed: Rc<RefCell<String>>,
}

impl SecureLeaf {
    fn new(role: Role, accept_text: bool) -> (SecureLeaf, NodeId, Rc<RefCell<String>>) {
        let id = NodeId::next();
        let typed = Rc::new(RefCell::new(String::new()));
        let leaf = SecureLeaf {
            id,
            role,
            accept_text,
            typed: typed.clone(),
        };
        (leaf, id, typed)
    }
}

impl Widget for SecureLeaf {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if let Event::Text(s) = ev {
            if self.accept_text {
                self.typed.borrow_mut().push_str(s);
                cx.request_redraw(self);
                return Handled::Yes;
            }
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Field",
            b.bounds(Size::new(160.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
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

fn key_ev(key: Key, mods: Mods, down: bool) -> Event {
    Event::Key { key, mods, down }
}

fn stopped_samples() -> Vec<Event> {
    let shift_alt = Mods {
        shift: true,
        alt: true,
        ..Mods::NONE
    };
    vec![
        key_ev(Key::Char('p'), shift_alt, true),
        Event::Text("p".into()),
        Event::Paste("secret".into()),
        Event::ImeCommit("你".into()),
        Event::ImePreedit {
            text: "ni".into(),
            caret: 2,
        },
        Event::ImeReplace {
            range: (0, 0),
            text: "x".into(),
        },
    ]
}

fn cmd_key(ch: char) -> Event {
    key_ev(
        Key::Char(ch),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
        true,
    )
}

#[test]
fn typing_r_in_secure_child_hides_key_and_text_from_parent_while_cmd_w_and_tab_work() {
    let (sec, sec_id, typed) = SecureLeaf::new(Role::SecureTextField, true);
    let (next, next_id, _) = SecureLeaf::new(Role::TextField, true);
    let (parent, parent_seen) = RecordingParent::new(vec![Box::new(sec), Box::new(next)]);
    let mut app = App::new(Box::new(Column::new().push(parent)), Theme::light());
    assert!(app.set_focus(Some(sec_id)).0);

    let (down_handled, _) = app.handle_event(key_ev(Key::Char('r'), Mods::NONE, true));
    assert_eq!(down_handled, Handled::No);
    if !down_handled.is_handled() {
        assert_eq!(app.handle_event(Event::Text("r".into())).0, Handled::Yes);
    }
    let up_r = key_ev(Key::Char('r'), Mods::NONE, false);
    assert_eq!(app.handle_event(up_r).0, Handled::No);
    assert_eq!(typed.borrow().as_str(), "r");
    assert!(parent_seen.borrow().is_empty());

    let close = cmd_key('w');
    assert_eq!(app.handle_event(close.clone()).0, Handled::Yes);
    assert_eq!(*parent_seen.borrow(), vec![close]);

    let _ = app.handle(key_ev(Key::Tab, Mods::NONE, true));
    assert_eq!(app.focus(), Some(next_id));
}

#[test]
fn declined_text_paste_and_ime_events_stop_at_secure_field_while_ctrl_and_nav_bubble() {
    let (sec, sec_id, _) = SecureLeaf::new(Role::SecureTextField, false);
    let (parent, parent_seen) = RecordingParent::new(vec![Box::new(sec)]);
    let mut app = App::new(Box::new(parent), Theme::light());
    assert!(app.set_focus(Some(sec_id)).0);

    for ev in stopped_samples() {
        assert_eq!(app.handle_event(ev).0, Handled::No);
    }
    assert!(parent_seen.borrow().is_empty());

    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let ctrl_a = key_ev(Key::Char('a'), ctrl, true);
    assert_eq!(app.handle_event(ctrl_a).0, Handled::Yes);
    let navs = [
        Key::Enter,
        Key::Backspace,
        Key::Delete,
        Key::Left,
        Key::Escape,
    ];
    for nav in navs {
        let _ = app.handle(key_ev(nav, Mods::NONE, true));
    }
    assert_eq!(parent_seen.borrow().len(), 6);
}

/// `typing_mods` lists the modifier sets that leave a space bar press typing a space.
fn typing_mods() -> [Mods; 4] {
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let alt = Mods {
        alt: true,
        ..Mods::NONE
    };
    [Mods::NONE, shift, alt, Mods { alt: true, ..shift }]
}

#[test]
fn space_in_secure_child_never_reaches_space_handling_parent_while_cmd_space_does() {
    let (sec, sec_id, _) = SecureLeaf::new(Role::SecureTextField, true);
    let (parent, parent_seen) = RecordingParent::new(vec![Box::new(sec)]);
    let mut app = App::new(Box::new(parent), Theme::light());
    assert!(app.set_focus(Some(sec_id)).0);

    for mods in typing_mods() {
        for down in [true, false] {
            let space = key_ev(Key::Space, mods, down);
            assert_eq!(app.handle_event(space).0, Handled::No);
        }
    }
    assert!(parent_seen.borrow().is_empty());

    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    let cmd_space = key_ev(Key::Space, cmd, true);
    assert_eq!(app.handle_event(cmd_space.clone()).0, Handled::Yes);
    assert_eq!(*parent_seen.borrow(), vec![cmd_space]);
}
