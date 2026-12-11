//! Test widgets that publish a secure field under their own id, a key or another widget's id.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, AppEffect, Event, EventCx,
    Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Widget,
};

pub const SECRET: &str = "correct horse battery staple";
pub const PART_SIZE: Size = Size::new(120.0, 32.0);

pub type Shared<T> = Rc<RefCell<T>>;

/// `Plain` is a plain focusable text field. When `leaks` is set, it writes `SECRET` on every event
/// it gets. It drains the effects queued on it.
pub struct Plain {
    pub id: NodeId,
    pub leaks: bool,
    pub queued: Shared<Vec<AppEffect>>,
}

/// `Slot` names the id a `Field` publishes its secure field under.
#[derive(Clone)]
pub enum Slot {
    Own,
    Key(A11yKey),
    Id(NodeId),
}

/// `Field` publishes a secure field under `slot` while `shown` is set. With `group` set, a plain
/// group under its own id holds the field. Its child publishes inside the field. It counts the
/// events it gets, writes `SECRET` on each one and drains its queue.
pub struct Field {
    pub id: NodeId,
    pub slot: Slot,
    pub group: bool,
    pub stops: Vec<NodeId>,
    pub shown: Rc<Cell<bool>>,
    pub events: Rc<Cell<usize>>,
    pub queued: Shared<Vec<AppEffect>>,
    pub child: Option<Echo>,
}

/// `Echo` publishes a text node under `node` and answers `Escape` with a clipboard write.
pub struct Echo {
    pub id: NodeId,
    pub node: NodeId,
    pub escapes: Rc<Cell<usize>>,
}

/// `Decoy` publishes nothing, yet names `stops` as its focus stops.
pub struct Decoy {
    pub id: NodeId,
    pub stops: Vec<NodeId>,
}

/// `Turner` tries to give `target`, a node another widget published, the role `role` through
/// `node_mut`. It publishes no node of its own. `reached` tells whether `node_mut` returned it.
pub struct Turner {
    pub id: NodeId,
    pub target: NodeId,
    pub role: Role,
    pub reached: Rc<Cell<bool>>,
}

pub fn shared<T>(value: T) -> Shared<T> {
    Rc::new(RefCell::new(value))
}

pub fn plain(leaks: bool) -> Plain {
    Plain {
        id: NodeId::next(),
        leaks,
        queued: shared(Vec::new()),
    }
}

pub fn field(slot: Slot) -> Field {
    Field {
        id: NodeId::next(),
        slot,
        group: false,
        stops: Vec::new(),
        shown: Rc::new(Cell::new(true)),
        events: Rc::new(Cell::new(0)),
        queued: shared(Vec::new()),
        child: None,
    }
}

/// `echo` builds an `Echo` that publishes under its own id when `own`, else under a fresh id.
pub fn echo(own: bool) -> Echo {
    let id = NodeId::next();
    Echo {
        id,
        node: if own { id } else { NodeId::next() },
        escapes: Rc::new(Cell::new(0)),
    }
}

pub fn seed_key() -> A11yKey {
    A11yKey::model("seed", 0)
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

pub fn escape() -> Event {
    Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    }
}

macro_rules! leaf_widget {
    () => {
        fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
            PART_SIZE
        }
        fn paint(&self, _cx: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

impl Widget for Plain {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        if !self.leaks {
            return Handled::No;
        }
        cx.set_clipboard(self, SECRET.into());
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
}

impl Field {
    /// `build_field` places the child inside the field, so the child publishes its node there.
    fn build_field(&self, b: &mut A11yBuilder) -> NodeId {
        let id = match &self.slot {
            Slot::Own => self.id,
            Slot::Key(key) => b.id_for_key(key.clone()),
            Slot::Id(id) => *id,
        };
        b.with_node(node(id, Role::SecureTextField, b), |b| {
            if let Some(child) = &self.child {
                let _ = b.build_child(child);
            }
        })
    }
}

impl Widget for Field {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        self.events.set(self.events.get() + 1);
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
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
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        let shown = self.child.iter().filter(|_| self.shown.get());
        shown.map(|c| c as &dyn Widget).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        let shown = self.shown.get();
        let child = self.child.iter_mut().filter(|_| shown);
        child.map(|c| c as &mut dyn Widget).collect()
    }
}

impl Widget for Echo {
    leaf_widget!();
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
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(node(self.node, Role::Text, b)))
    }
}

impl Widget for Decoy {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
}

impl Widget for Turner {
    leaf_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = b.node_mut(self.target);
        self.reached.set(node.is_some());
        if let Some(node) = node {
            node.role = self.role;
        }
        None
    }
}
