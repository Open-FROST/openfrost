//! Test widgets for secure nodes that a widget publishes under its own id or under another id.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, AppEffect, Event, EventCx,
    Handled, Key, LayoutCx, NodeId, PaintCx, Role, Size, States, Widget,
};

pub const SECRET: &str = "correct horse battery staple";
pub const PART_SIZE: Size = Size::new(120.0, 32.0);

pub type Shared<T> = Rc<RefCell<T>>;

/// `Leaky` is a plain focusable text field. It writes `SECRET` on every event it gets and drains
/// the effects queued on it.
pub struct Leaky {
    pub id: NodeId,
    pub queued: Shared<Vec<AppEffect>>,
}

/// `Field` publishes a secure field under the id that `key` maps to, or under its own id without
/// a key. With `group` set, a plain group under its own id holds the field. Its child publishes
/// inside the field. It writes `SECRET` on every event it gets and drains its queue.
pub struct Field {
    pub id: NodeId,
    pub key: Option<A11yKey>,
    pub group: bool,
    pub shown: Rc<Cell<bool>>,
    pub queued: Shared<Vec<AppEffect>>,
    pub child: Option<Echo>,
}

/// `Echo` publishes a text node under `node` and answers `Escape` with a clipboard write.
pub struct Echo {
    pub id: NodeId,
    pub node: NodeId,
    pub escapes: Rc<Cell<usize>>,
}

pub fn shared<T>(value: T) -> Shared<T> {
    Rc::new(RefCell::new(value))
}

pub fn leaky() -> Leaky {
    Leaky {
        id: NodeId::next(),
        queued: shared(Vec::new()),
    }
}

pub fn field(key: Option<A11yKey>, group: bool, child: Option<Echo>) -> Field {
    Field {
        id: NodeId::next(),
        key,
        group,
        shown: Rc::new(Cell::new(true)),
        queued: shared(Vec::new()),
        child,
    }
}

/// `echo` builds an `Echo` that publishes under its own id when `claimed`, else under a fresh id.
pub fn echo(claimed: bool) -> Echo {
    let id = NodeId::next();
    Echo {
        id,
        node: if claimed { id } else { NodeId::next() },
        escapes: Rc::new(Cell::new(0)),
    }
}

pub fn seed_key() -> Option<A11yKey> {
    Some(A11yKey::model("seed", 0))
}

pub fn node(id: NodeId, role: Role, b: &A11yBuilder) -> A11yNode {
    A11yNode::new(id, role, "Part", b.bounds(PART_SIZE))
}

pub fn queue_secret(queued: &Shared<Vec<AppEffect>>) {
    queued
        .borrow_mut()
        .push(AppEffect::Clipboard(SECRET.into()));
}

pub fn writes_clipboard(effects: &[AppEffect]) -> bool {
    effects
        .iter()
        .any(|fx| matches!(fx, AppEffect::Clipboard(_)))
}

macro_rules! plain_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Leaky {
    plain_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.id, Role::TextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

impl Field {
    fn build_field(&self, b: &mut A11yBuilder) -> NodeId {
        let id = match &self.key {
            Some(key) => b.id_for_key(key.clone()),
            None => self.id,
        };
        b.with_node(node(id, Role::SecureTextField, b), |b| {
            if let Some(child) = &self.child {
                let _ = child.build_a11y(b);
            }
        })
    }
}

impl Widget for Field {
    plain_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !self.shown.get() {
            return None;
        }
        if !self.group {
            return Some(self.build_field(b));
        }
        Some(b.with_node(node(self.id, Role::Group, b), |b| {
            let _ = self.build_field(b);
        }))
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.child.iter().map(|c| c as &dyn Widget).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.child
            .iter_mut()
            .map(|c| c as &mut dyn Widget)
            .collect()
    }
}

impl Widget for Echo {
    plain_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Key {
            key: Key::Escape, ..
        } = ev
        else {
            return Handled::No;
        };
        self.escapes.set(self.escapes.get() + 1);
        cx.set_clipboard(SECRET.into());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(node(self.node, Role::Text, b)))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
