//! Composite list and Escape handler widgets for integration tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, Announcement, Event,
    EventCx, Handled, Key, LayoutCx, NodeId, PaintCx, Point, Rect, Relations, Role, Size, States,
    Widget,
};

pub struct EscHandler {
    id: NodeId,
    tag: &'static str,
    consume: bool,
    log: Rc<RefCell<Vec<&'static str>>>,
    child: Box<dyn Widget>,
    size: Size,
}

impl EscHandler {
    pub fn new(
        id: NodeId,
        tag: &'static str,
        consume: bool,
        log: Rc<RefCell<Vec<&'static str>>>,
        child: impl Widget + 'static,
    ) -> EscHandler {
        EscHandler {
            id,
            tag,
            consume,
            log,
            child: Box::new(child),
            size: Size::ZERO,
        }
    }
}

impl Widget for EscHandler {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.child.layout(cx, max);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Escape,
                down: true,
                ..
            }
        ) {
            self.log.borrow_mut().push(self.tag);
            if self.consume {
                cx.announce(self, Announcement::polite(format!("Closed {}", self.tag)));
                return Handled::Yes;
            }
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        builder.build_child(self.child.as_ref())
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, action, v)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut *self.child as &mut dyn Widget]
    }
}

pub struct CompositeList {
    id: NodeId,
    name: String,
    items: Vec<(u64, String, bool, bool)>,
    active: usize,
    size: Size,
}

impl CompositeList {
    pub fn new(id: NodeId, name: &str, items: Vec<(u64, &str)>) -> CompositeList {
        let items = items
            .into_iter()
            .map(|(k, s)| (k, s.to_string(), false, false))
            .collect();
        CompositeList {
            id,
            name: name.to_string(),
            items,
            active: 0,
            size: Size::ZERO,
        }
    }

    fn handle_nav(&mut self, key: Key) -> bool {
        match key {
            Key::Down if self.active + 1 < self.items.len() => self.active += 1,
            Key::Up if self.active > 0 => self.active -= 1,
            Key::Space => self.items[self.active].2 = !self.items[self.active].2,
            Key::Right => self.items[self.active].3 = true,
            Key::Left => self.items[self.active].3 = false,
            _ => return false,
        }
        true
    }

    fn handle_mutate(&mut self, key: Key) -> bool {
        match key {
            Key::Char('r') => self.items.reverse(),
            Key::Char('d') if self.items.len() > 1 => {
                self.items.pop();
                self.active = self.active.min(self.items.len() - 1);
            }
            Key::Char('n') => self.items[self.active].1.push_str(" updated"),
            _ => return false,
        }
        true
    }
}

impl Widget for CompositeList {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(
            max.w.min(200.0),
            (self.items.len() as f32 * 24.0).min(max.h),
        );
        self.size
    }

    fn paint(&self, _cx: &mut PaintCx) {}

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Key {
            key, down: true, ..
        } = *ev
        else {
            return Handled::No;
        };
        if self.handle_nav(key) || self.handle_mutate(key) {
            cx.request_redraw(self);
            return Handled::Yes;
        }
        Handled::No
    }

    fn focusable(&self) -> bool {
        true
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut list = A11yNode::new(self.id, Role::List, &self.name, builder.bounds(self.size));
        list.states = States::FOCUSABLE | States::MULTISELECTABLE;
        list.actions.focus = true;
        let mut active_id = None;
        let list_id = builder.with_node(list, |b| {
            for (idx, (key, label, sel, exp)) in self.items.iter().enumerate() {
                let item_id = b.id_for_key(A11yKey::model("list-item", *key));
                if idx == self.active {
                    active_id = Some(item_id);
                }
                let rect =
                    Rect::new(0.0, idx as f32 * 24.0, self.size.w, 24.0).translate(b.origin());
                let mut item = A11yNode::new(item_id, Role::Row, label, rect);
                item.states.set(States::SELECTED, *sel);
                item.states.set(States::EXPANDED, *exp);
                item.states.set(States::COLLAPSED, !*exp);
                item.actions.select = true;
                b.add_leaf(item);
            }
        });
        if let Some(node) = builder.node_mut(list_id) {
            node.relations = Relations {
                active_descendant: active_id,
                ..Relations::default()
            };
        }
        Some(list_id)
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::Focus {
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
