//! These tests verify targeted `App::deliver_to` eligibility and non-bubbling delivery.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{ModalOverlay, TestButton};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx,
    Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, Size, States, Theme, Widget,
};

struct TargetSpy {
    id: NodeId,
    label: &'static str,
    states: States,
    accept: bool,
    seen: Rc<RefCell<Vec<(&'static str, Event)>>>,
    child: Option<Box<dyn Widget>>,
}

impl TargetSpy {
    fn leaf(
        id: NodeId,
        label: &'static str,
        states: States,
        accept: bool,
        seen: Rc<RefCell<Vec<(&'static str, Event)>>>,
    ) -> TargetSpy {
        TargetSpy {
            id,
            label,
            states,
            accept,
            seen,
            child: None,
        }
    }
}

impl Widget for TargetSpy {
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
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.seen.borrow_mut().push((self.label, ev.clone()));
        cx.request_redraw(self);
        if self.accept {
            Handled::Yes
        } else {
            Handled::No
        }
    }
    fn focusable(&self) -> bool {
        self.states.contains(States::FOCUSABLE)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Group,
            self.label,
            b.bounds(Size::new(120.0, 32.0)),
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

#[test]
fn deliver_to_reaches_only_target_widget_without_bubbling_or_root_fallback() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (leaf_id, parent_id, missing_id) = (NodeId::next(), NodeId::next(), NodeId::next());
    let leaf = TargetSpy::leaf(leaf_id, "leaf", States::FOCUSABLE, false, seen.clone());
    let parent = TargetSpy {
        id: parent_id,
        label: "parent",
        states: States::default(),
        accept: true,
        seen: seen.clone(),
        child: Some(Box::new(leaf)),
    };
    let mut app = App::new(Box::new(parent), Theme::light());

    let cancel = Event::ImePreedit {
        text: String::new(),
        caret: 0,
    };
    let (handled, fx) = app.deliver_to(leaf_id, cancel.clone());
    assert_eq!(handled, Handled::No);
    assert!(!fx.is_empty());
    assert_eq!(*seen.borrow(), vec![("leaf", cancel.clone())]);

    let (missing, missing_fx) = app.deliver_to(missing_id, cancel);
    assert_eq!(missing, Handled::No);
    assert!(missing_fx.is_empty());
    assert_eq!(seen.borrow().len(), 1);
}

#[test]
fn deliver_to_rejects_disabled_and_inaccessible_nodes() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (dis_id, hid_id) = (NodeId::next(), NodeId::next());
    let dis = TargetSpy::leaf(dis_id, "dis", States::DISABLED, true, seen.clone());
    let hid = TargetSpy::leaf(hid_id, "hid", States::INACCESSIBLE, true, seen.clone());
    let mut app = App::new(Box::new(Column::new().push(dis).push(hid)), Theme::light());
    let ev = Event::MenuCommand(4);
    assert_eq!(app.deliver_to(dis_id, ev.clone()).0, Handled::No);
    assert_eq!(app.deliver_to(hid_id, ev).0, Handled::No);
    assert!(seen.borrow().is_empty());
}

#[test]
fn deliver_to_rejects_nodes_behind_an_open_modal() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (bg_id, dlg_id, ok_id) = (NodeId::next(), NodeId::next(), NodeId::next());
    let bg = TargetSpy::leaf(bg_id, "bg", States::FOCUSABLE, true, seen.clone());
    let open = Rc::new(RefCell::new(true));
    let mut ids = NodeIdMap::new();
    let _ = ids.id_for_key(A11yKey::widget("dlg"));
    let ok = TestButton::new(ok_id, "OK", Size::new(80.0, 32.0), Rc::new(RefCell::new(0)));
    let overlay = ModalOverlay::new(NodeId::next(), dlg_id, open, bg, ok);
    let mut app = App::with_id_map(Box::new(overlay), Theme::light(), ids);
    assert_eq!(app.deliver_to(bg_id, Event::MenuCommand(4)).0, Handled::No);
    assert!(seen.borrow().is_empty());
}

/// `StopSpy` publishes a second focus stop under its own node, the way a table publishes its
/// header row.
struct StopSpy {
    id: NodeId,
    stop: NodeId,
    seen: Rc<RefCell<Vec<Event>>>,
}

impl Widget for StopSpy {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 64.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.seen.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop, self.id]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Group,
            "body",
            b.bounds(Size::new(120.0, 64.0)),
        );
        node.states = States::FOCUSABLE;
        let mut stop = A11yNode::new(
            self.stop,
            Role::Row,
            "head",
            b.bounds(Size::new(120.0, 32.0)),
        );
        stop.states = States::FOCUSABLE;
        Some(b.with_node(node, |b| {
            let _ = b.add_leaf(stop);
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
fn deliver_to_reaches_the_widget_that_owns_a_focus_stop() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (id, stop) = (NodeId::next(), NodeId::next());
    let spy = StopSpy {
        id,
        stop,
        seen: seen.clone(),
    };
    let mut app = App::new(Box::new(spy), Theme::light());
    let (handled, _) = app.deliver_to(stop, Event::MenuCommand(4));
    assert_eq!(handled, Handled::Yes);
    assert_eq!(*seen.borrow(), vec![Event::MenuCommand(4)]);
}
