//! Small container for changing placement, focus and the modal stack during a turn.

use ofw_ui::*;
use std::cell::Cell;
use std::rc::Rc;

type Handler = Box<dyn Fn(&mut Host, &mut EventCx, &Event) -> Handled>;
type Layout = Box<dyn Fn(&mut Host)>;

pub struct Host {
    pub id: NodeId,
    pub children: Vec<Box<dyn Widget>>,
    pub stops: Vec<NodeId>,
    pub modal: Option<bool>,
    pub request: Rc<Cell<Option<Option<NodeId>>>>,
    pub event: Option<Handler>,
    pub layout: Option<Layout>,
    pub press: Option<NodeId>,
    pub catch: bool,
    pub panic: bool,
    pub panic_on_drain: bool,
}

impl Host {
    pub fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            id: NodeId::next(),
            children,
            stops: vec![],
            modal: None,
            request: Rc::default(),
            event: None,
            layout: None,
            press: None,
            catch: false,
            panic: false,
            panic_on_drain: false,
        }
    }

    pub fn modal(ids: &[NodeId], disabled: bool) -> Self {
        let mut host = Self::new(vec![Box::new(super::buttons(ids))]);
        host.modal = Some(disabled);
        host
    }

    pub fn child<T: Widget>(&mut self, slot: usize) -> &mut T {
        super::cast(self.children[slot].as_mut())
    }
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        self.stops.clone()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        if let Some(f) = self.layout.take() {
            f(self);
            self.layout = Some(f);
        }
        for child in &mut self.children {
            let _ = child.layout(cx, max);
        }
        max
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Some(f) = self.event.take() else {
            return Handled::No;
        };
        let handled = f(self, cx, ev);
        self.event = Some(f);
        handled
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        assert!(!self.panic, "child build aborted");
        if self.catch {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                b.build_child(self.children[0].as_ref())
            }));
            return None;
        }
        if self.press.is_some() {
            let mut n = A11yNode::new(self.id, Role::Button, "Press", Rect::ZERO);
            n.actions.press = true;
            return Some(b.add_leaf(n));
        }
        let disabled = self.modal?;
        let mut n = A11yNode::new(self.id, Role::Dialog, "Modal", Rect::ZERO);
        n.states = States::MODAL;
        if disabled {
            n.states.insert(States::DISABLED);
        }
        Some(b.with_node(n, |b| {
            for child in &self.children {
                let _ = b.build_child(child.as_ref());
            }
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        self.request.set(self.press.map(Some));
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.children.iter().map(|c| c.as_ref()).collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        self.children.iter_mut().map(|c| c.as_mut()).collect()
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        assert!(!std::mem::take(&mut self.panic_on_drain), "drain aborted");
        Vec::new()
    }
    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.request.take()
    }
}
