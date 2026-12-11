//! These tests verify that keyboard-routed events never reach disabled or inaccessible widgets by
//! focus, by bubbling or by the root fallback, and never reach a widget whose node the secure
//! field seal removed.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::EscHandler;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

struct KeyProbe {
    id: NodeId,
    role: Role,
    states: States,
    seen: Rc<RefCell<Vec<Event>>>,
    child: Option<Box<dyn Widget>>,
}

impl KeyProbe {
    fn leaf(states: States) -> (KeyProbe, NodeId, Rc<RefCell<Vec<Event>>>) {
        let id = NodeId::next();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let probe = KeyProbe {
            id,
            role: Role::TextField,
            states,
            seen: seen.clone(),
            child: None,
        };
        (probe, id, seen)
    }
}

impl Widget for KeyProbe {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        if let Some(child) = &mut self.child {
            let _ = child.layout(cx, max);
        }
        Size::new(140.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.seen.borrow_mut().push(ev.clone());
        Handled::No
    }
    fn focusable(&self) -> bool {
        self.states.contains(States::FOCUSABLE)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Probe",
            b.bounds(Size::new(140.0, 32.0)),
        );
        node.states = self.states;
        match &self.child {
            Some(child) => Some(b.with_node(node, |b| {
                let _ = b.build_child(child.as_ref());
            })),
            None => Some(b.add_leaf(node)),
        }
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

fn keyboard_routed_samples() -> Vec<Event> {
    vec![
        Event::Key {
            key: Key::Char('a'),
            mods: Mods::NONE,
            down: true,
        },
        Event::Key {
            key: Key::Escape,
            mods: Mods::NONE,
            down: true,
        },
        Event::Text("x".into()),
        Event::Paste("x".into()),
        Event::MenuCommand(7),
        Event::ImePreedit {
            text: "n".into(),
            caret: 1,
        },
        Event::ImeCommit("你".into()),
        Event::ImeReplace {
            range: (0, 0),
            text: "x".into(),
        },
    ]
}

#[test]
fn disabled_root_receives_no_keyboard_routed_events() {
    let (root, _, seen) = KeyProbe::leaf(States::FOCUSABLE | States::DISABLED);
    let mut app = App::new(Box::new(root), Theme::light());
    assert_eq!(app.focus(), None);
    for ev in keyboard_routed_samples() {
        let _ = app.handle(ev);
    }
    assert!(seen.borrow().is_empty());
}

#[test]
fn inaccessible_root_receives_no_keyboard_routed_events() {
    let (root, _, seen) = KeyProbe::leaf(States::FOCUSABLE | States::INACCESSIBLE);
    let mut app = App::new(Box::new(root), Theme::light());
    assert_eq!(app.focus(), None);
    for ev in keyboard_routed_samples() {
        let _ = app.handle(ev);
    }
    assert!(seen.borrow().is_empty());
}

#[test]
fn disabled_and_inaccessible_ancestors_receive_no_bubbled_keyboard_events() {
    for anc_state in [States::DISABLED, States::INACCESSIBLE] {
        let (leaf, leaf_id, leaf_seen) = KeyProbe::leaf(States::FOCUSABLE);
        let anc_seen = Rc::new(RefCell::new(Vec::new()));
        let ancestor = KeyProbe {
            id: NodeId::next(),
            role: Role::Group,
            states: anc_state,
            seen: anc_seen.clone(),
            child: Some(Box::new(leaf)),
        };
        let mut app = App::new(Box::new(ancestor), Theme::light());
        assert!(app.set_focus(Some(leaf_id)).0);
        let samples = keyboard_routed_samples();
        let count = samples.len();
        for ev in samples {
            let _ = app.handle(ev);
        }
        assert_eq!(leaf_seen.borrow().len(), count);
        assert!(anc_seen.borrow().is_empty());
    }
}

#[test]
fn sealed_widgets_take_no_keys_while_paint_only_widgets_still_do() {
    for sealed_states in [States::EMPTY, States::DISABLED] {
        let (sealed, _, sealed_seen) = KeyProbe::leaf(sealed_states);
        let field_id = NodeId::next();
        let field = KeyProbe {
            id: field_id,
            role: Role::SecureTextField,
            states: States::FOCUSABLE,
            seen: Rc::new(RefCell::new(Vec::new())),
            child: Some(Box::new(sealed)),
        };
        let (plain, plain_id, _) = KeyProbe::leaf(States::FOCUSABLE);
        let log = Rc::new(RefCell::new(Vec::new()));
        let painter = EscHandler::new(NodeId::next(), "painter", false, log.clone(), plain);
        let root = Column::new().push(painter).push(field);
        let mut app = App::new(Box::new(root), Theme::light());
        for focus in [Some(plain_id), Some(field_id), None] {
            let _ = app.set_focus(focus);
            for ev in keyboard_routed_samples() {
                let _ = app.handle(ev);
            }
        }
        assert!(sealed_seen.borrow().is_empty());
        assert_eq!(*log.borrow(), vec!["painter"; 3]);
    }
}
