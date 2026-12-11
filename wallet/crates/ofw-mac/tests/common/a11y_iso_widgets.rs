//! Mock widgets for window-lock, modal-isolation and disabled-field accessibility tests.

use std::cell::Cell;
use std::rc::Rc;

use super::a11y_text_mock::TextMock;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Role, Size, States, Widget,
};

pub struct LockTrigger {
    pub id: NodeId,
    pub dup: NodeId,
    pub locked: Rc<Cell<bool>>,
}

impl Widget for LockTrigger {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if matches!(
            ev,
            Event::Key {
                key: Key::Enter,
                down: true,
                ..
            }
        ) {
            self.locked.set(true);
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(120.0, 32.0);
        let mut node = A11yNode::new(self.id, Role::Button, "Lock", b.bounds(sz));
        node.states = States::FOCUSABLE;
        let live = b.add_leaf(node);
        if self.locked.get() {
            for label in ["A", "B"] {
                let mut d = A11yNode::new(
                    self.dup,
                    Role::Button,
                    label,
                    b.bounds(Size::new(10.0, 10.0)),
                );
                d.states = States::FOCUSABLE;
                let _ = b.add_leaf(d);
            }
        }
        Some(live)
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

pub struct ModalToggle {
    pub id: NodeId,
    pub open: Rc<Cell<bool>>,
    pub owns: Option<NodeId>,
}

impl Widget for ModalToggle {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !self.open.get() {
            return None;
        }
        let mut node = A11yNode::new(
            self.id,
            Role::Dialog,
            "Confirm",
            b.bounds(Size::new(120.0, 32.0)),
        );
        node.states = States::MODAL;
        if let Some(owned) = self.owns {
            node.relations.owns.push(owned);
        }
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

pub struct DisabledField {
    pub inner: TextMock,
}

impl Widget for DisabledField {
    fn id(&self) -> NodeId {
        self.inner.id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inner.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.inner.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.inner.event(cx, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.inner.id,
            Role::TextField,
            "Off",
            b.bounds(Size::new(240.0, 40.0)),
        );
        node.states = States::DISABLED | States::EDITABLE;
        node.actions.press = true;
        node.text = Some(self.inner.info.clone());
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.inner.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct ExpandMock {
    pub id: NodeId,
    pub expanded: Rc<Cell<bool>>,
    pub disabled: bool,
}

impl Widget for ExpandMock {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(140.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(140.0, 32.0);
        let mut node = A11yNode::new(self.id, Role::Row, "Details", b.bounds(sz));
        node.states = if self.expanded.get() {
            States::EXPANDED
        } else {
            States::COLLAPSED
        };
        if self.disabled {
            node.states.insert(States::DISABLED);
        }
        node.actions.expand = true;
        node.actions.collapse = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::Expand => {
                self.expanded.set(true);
                A11yResult::Handled
            }
            A11yAction::Collapse => {
                self.expanded.set(false);
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct GroupWrap {
    pub id: NodeId,
    pub child: Box<dyn Widget>,
}

impl Widget for GroupWrap {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.child.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.child.event(cx, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(200.0, 40.0);
        let node = A11yNode::new(self.id, Role::Group, "Box", b.bounds(sz));
        Some(b.with_node(node, |b| {
            let _ = b.build_child(self.child.as_ref());
        }))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}
