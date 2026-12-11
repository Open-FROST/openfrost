//! `Script` widgets publish whatever nodes a test builds, and helpers check that a tree keeps the
//! secret sealed.

#![allow(dead_code)]

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, App, AppEffect, Column,
    Event, EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

use crate::publisher_support::{
    node, queue_secret, shared, writes_clipboard, Shared, PART_SIZE, SECRET,
};
use crate::secret_support::holds_secret;

pub type Build = Box<dyn Fn(&mut A11yBuilder) -> Option<NodeId>>;

/// `Script` publishes what `build` adds and declares `stops` as its focus stops. It writes
/// `SECRET` on every event it gets and drains its queues of effects and accessibility events.
pub struct Script {
    pub id: NodeId,
    pub stops: Vec<NodeId>,
    pub queued: Shared<Vec<AppEffect>>,
    pub events: Shared<Vec<A11yEvent>>,
    pub build: Build,
}

pub fn script(build: impl Fn(&mut A11yBuilder) -> Option<NodeId> + 'static) -> Script {
    Script {
        id: NodeId::next(),
        stops: Vec::new(),
        queued: shared(Vec::new()),
        events: shared(Vec::new()),
        build: Box::new(build),
    }
}

impl Widget for Script {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        (self.build)(b)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.events.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `Wrap` publishes the node `node` builds and builds each of `children` inside it. It declares
/// `stops` as its focus stops, writes `SECRET` on every event it gets and drains its queue.
pub struct Wrap {
    pub id: NodeId,
    pub stops: Vec<NodeId>,
    pub queued: Shared<Vec<AppEffect>>,
    pub node: Box<dyn Fn(&A11yBuilder) -> A11yNode>,
    pub children: Vec<Box<dyn Widget>>,
}

pub fn wrap(
    node: impl Fn(&A11yBuilder) -> A11yNode + 'static,
    children: Vec<Box<dyn Widget>>,
) -> Wrap {
    Wrap {
        id: NodeId::next(),
        stops: Vec::new(),
        queued: shared(Vec::new()),
        node: Box::new(node),
        children,
    }
}

impl Widget for Wrap {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = (self.node)(b);
        Some(b.with_node(node, |b| {
            for child in &self.children {
                let _ = b.build_child(child.as_ref());
            }
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(|c| c.as_ref()).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children
            .iter_mut()
            .map(|c| c.as_mut() as &mut dyn Widget)
            .collect()
    }
}

/// `button` builds a focusable button under `id` that a user can press.
pub fn button(id: NodeId) -> Script {
    script(move |b| {
        let mut button = node(id, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.actions.press = true;
        Some(b.add_leaf(button))
    })
}

/// `secure` builds a focusable secure field node under `id` that owns `owns`.
pub fn secure(id: NodeId, owns: &[NodeId], b: &A11yBuilder) -> A11yNode {
    let mut field = node(id, Role::SecureTextField, b);
    field.states = States::FOCUSABLE | States::EDITABLE;
    field.relations.owns.extend(owns);
    field
}

/// `secret` builds a text node under `id` that echoes what the user typed.
pub fn secret(id: NodeId, b: &A11yBuilder) -> A11yNode {
    A11yNode::new(id, Role::Text, SECRET, b.bounds(PART_SIZE))
}

/// `mount` puts `scripts` in a column and returns the app with each script's queue.
pub fn mount(scripts: Vec<Script>) -> (App, Vec<Shared<Vec<AppEffect>>>) {
    let queues = scripts.iter().map(|s| s.queued.clone()).collect();
    let root = scripts.into_iter().fold(Column::new(), Column::push);
    (App::new(Box::new(root), Theme::light()), queues)
}

/// `assert_sealed` checks that the tree is valid and holds no secret, and that each script's
/// queued write drops.
pub fn assert_sealed(app: &mut App, queues: &[Shared<Vec<AppEffect>>]) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("the sealed tree is valid");
    assert!(!holds_secret(&snap, SECRET), "the secret stayed published");
    for queued in queues {
        queue_secret(queued);
    }
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}
