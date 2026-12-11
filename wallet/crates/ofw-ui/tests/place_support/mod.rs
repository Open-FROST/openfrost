//! `Holder` is a container that builds its children the way a test picks, and `Ear` is a leaf that
//! records each event it hears.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, LayoutCx, NodeId,
    PaintCx, Rect, Role, Size, States, Widget,
};

use crate::publisher_support::{node, PART_SIZE};

pub type Heard = Rc<RefCell<Vec<Event>>>;

/// `Mode` names how a `Holder` builds its children.
#[derive(Clone, Copy)]
pub enum Mode {
    /// The holder places each child through `build_child`.
    Place,
    /// The holder places no child, so the toolkit places them.
    Skip,
    /// The holder calls each child's `build_a11y` itself.
    Direct,
    /// The holder places its first child twice.
    Twice,
    /// The holder places a widget that isn't among its children.
    Stranger,
}

/// `Holder` publishes a node of `role` under its own id, when it has a role, and builds its
/// children inside that node as `mode` says. It declares `stops` as its focus stops. It records
/// each event it gets and takes each key itself. It hands every other event to each child.
pub struct Holder {
    pub id: NodeId,
    pub role: Option<Role>,
    pub mode: Mode,
    pub kids: Vec<Box<dyn Widget>>,
    pub stranger: Ear,
    pub stops: Vec<NodeId>,
    pub heard: Heard,
}

/// `Ear` records each event and action it gets and handles it. It publishes a focusable button
/// under `node` when it has one, and then takes the pointer capture under `node` on a press. On
/// each event it records whether the app told it that it holds focus and the capture under
/// `node`, or under its own id without a node.
pub struct Ear {
    pub id: NodeId,
    pub node: Option<NodeId>,
    pub heard: Heard,
    pub acts: Rc<Cell<usize>>,
    pub focused: Rc<Cell<bool>>,
    pub captured: Rc<Cell<bool>>,
}

pub fn holder(role: Option<Role>, mode: Mode, kids: Vec<Box<dyn Widget>>) -> Holder {
    Holder {
        id: NodeId::next(),
        role,
        mode,
        kids,
        stranger: ear(Some(NodeId::next())),
        stops: Vec::new(),
        heard: Rc::new(RefCell::new(Vec::new())),
    }
}

/// `ear` builds an `Ear` that publishes under `node` when given.
pub fn ear(node: Option<NodeId>) -> Ear {
    Ear {
        id: NodeId::next(),
        node,
        heard: Rc::new(RefCell::new(Vec::new())),
        acts: Rc::new(Cell::new(0)),
        focused: Rc::new(Cell::new(false)),
        captured: Rc::new(Cell::new(false)),
    }
}

/// `parent_of` gives the parent of the node `id` in `app`'s snapshot.
pub fn parent_of(app: &App, id: NodeId) -> Option<NodeId> {
    app.a11y_snapshot().node(id).and_then(|node| node.parent)
}

impl Holder {
    fn build_kids(&self, b: &mut A11yBuilder) {
        match self.mode {
            Mode::Place => self.kids.iter().for_each(|kid| {
                let _ = b.build_child(kid.as_ref());
            }),
            Mode::Skip => {}
            Mode::Direct => self.kids.iter().for_each(|kid| {
                let _ = kid.build_a11y(b);
            }),
            Mode::Twice => (0..2).for_each(|_| {
                let _ = b.build_child(self.kids[0].as_ref());
            }),
            Mode::Stranger => {
                let _ = b.build_child(&self.stranger);
            }
        }
    }
}

impl Widget for Holder {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        for kid in &mut self.kids {
            let _ = kid.layout(cx, max);
        }
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.heard.borrow_mut().push(ev.clone());
        if matches!(ev, Event::Key { .. }) {
            return Handled::Yes;
        }
        let rect = Rect::new(0.0, 0.0, PART_SIZE.w, PART_SIZE.h);
        let mut handled = Handled::No;
        for kid in &mut self.kids {
            if cx.dispatch_child(rect, kid.as_mut(), ev).is_handled() {
                handled = Handled::Yes;
            }
        }
        handled
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let Some(role) = self.role else {
            self.build_kids(b);
            return None;
        };
        Some(b.with_node(node(self.id, role, b), |b| self.build_kids(b)))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.kids.iter().map(|kid| kid.as_ref()).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.kids
            .iter_mut()
            .map(|kid| kid.as_mut() as &mut dyn Widget)
            .collect()
    }
}

impl Widget for Ear {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let own = self.node.unwrap_or(self.id);
        self.focused.set(cx.is_focused(self, own));
        self.captured.set(cx.has_pointer_capture(self, own));
        if matches!(ev, Event::MouseDown { .. }) && self.node.is_some() {
            cx.capture_pointer(self, own);
        }
        self.heard.borrow_mut().push(ev.clone());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.node.into_iter().collect()
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut button = node(self.node?, Role::Button, b);
        button.states = States::FOCUSABLE;
        button.actions.press = true;
        Some(b.add_leaf(button))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        self.acts.set(self.acts.get() + 1);
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
