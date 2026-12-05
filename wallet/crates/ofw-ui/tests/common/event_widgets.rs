//! Widgets for accessibility event accumulation and diff tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yNode, A11yResult, A11yValue, Event, EventCx,
    Handled, Key, LayoutCx, NodeId, PaintCx, Rect, Relations, Role, Size, States, TextInfo, Widget,
};

pub struct ReparentWidget {
    pub id: NodeId,
    pub a_id: NodeId,
    pub b_id: NodeId,
    pub child_id: NodeId,
    pub in_b: bool,
    pub size: Size,
}

impl Widget for ReparentWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = max;
        max
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Char('m'),
                down: true,
                ..
            }
        ) {
            self.in_b = !self.in_b;
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let a = A11yNode::new(
            self.a_id,
            Role::Group,
            "Box A",
            Rect::new(0.0, 0.0, 100.0, 40.0),
        );
        let b_node = A11yNode::new(
            self.b_id,
            Role::Group,
            "Box B",
            Rect::new(0.0, 40.0, 100.0, 40.0),
        );
        let child = A11yNode::new(
            self.child_id,
            Role::Button,
            "Item",
            Rect::new(0.0, 0.0, 60.0, 24.0),
        );
        b.with_node(a, |b| {
            if !self.in_b {
                b.add_leaf(child.clone());
            }
        });
        b.with_node(b_node, |b| {
            if self.in_b {
                b.add_leaf(child);
            }
        });
        None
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

pub struct ImeCancelField {
    pub id: NodeId,
    pub text: String,
    pub marked: Option<(usize, usize)>,
}

impl Widget for ImeCancelField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match ev {
            Event::ImePreedit { text, .. } => {
                let start = self.text.chars().count();
                self.text.push_str(text);
                self.marked = Some((start, self.text.chars().count()));
                cx.request_redraw();
                Handled::Yes
            }
            Event::Key {
                key: Key::Escape,
                down: true,
                ..
            } => {
                if let Some((start, end)) = self.marked.take() {
                    let pre: String = self.text.chars().take(start).collect();
                    let suf: String = self.text.chars().skip(end).collect();
                    self.text = format!("{pre}{suf}");
                    cx.request_redraw();
                    return Handled::Yes;
                }
                Handled::No
            }
            _ => Handled::No,
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Input",
            b.bounds(Size::new(160.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.actions.focus = true;
        node.actions.set_text = true;
        node.text = Some(TextInfo {
            value: self.text.clone(),
            selection: (0, 0),
            caret: self.text.chars().count(),
            marked_range: self.marked,
            attributes: Vec::new(),
            char_bounds: Vec::new(),
        });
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

pub struct ComboAndNanWidget {
    pub id: NodeId,
    pub expanded: bool,
    pub val: i64,
    pub extra_child: bool,
    pub nan_range: bool,
}

impl Widget for ComboAndNanWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Char('e'),
                down: true,
                ..
            }
        ) {
            self.expanded = !self.expanded;
            self.val += 1;
            self.extra_child = true;
            cx.emit_a11y(A11yEvent::ValueChanged(self.id));
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::ComboBox,
            "Network",
            Rect::new(0.0, 0.0, 120.0, 32.0),
        );
        node.states = States::FOCUSABLE;
        node.states.set(States::EXPANDED, self.expanded);
        node.states.set(States::COLLAPSED, !self.expanded);
        node.value = if self.nan_range {
            Some(A11yValue::Range {
                value: Some(f64::NAN),
                min: 0.0,
                max: 10.0,
                step: 1.0,
                text: "NaN".into(),
            })
        } else {
            Some(A11yValue::int(self.val, format!("Item {}", self.val)))
        };
        Some(b.with_node(node, |b| {
            if self.extra_child {
                let opt_id = b.id_for_key(A11yKey::widget("opt"));
                b.add_leaf(A11yNode::new(
                    opt_id,
                    Role::ListItem,
                    "Signet",
                    Rect::new(0.0, 32.0, 120.0, 24.0),
                ));
            }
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

pub struct BackgroundComposite {
    pub id: NodeId,
    pub active_idx: Rc<RefCell<usize>>,
}

impl Widget for BackgroundComposite {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 48.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut list = A11yNode::new(
            self.id,
            Role::List,
            "Peers",
            Rect::new(0.0, 0.0, 120.0, 48.0),
        );
        list.states = States::FOCUSABLE;
        let mut active_id = None;
        let idx = *self.active_idx.borrow();
        let list_id = b.with_node(list, |b| {
            for i in 0..2 {
                let item_id = b.id_for_key(A11yKey::model("peer", i as u64));
                if i == idx {
                    active_id = Some(item_id);
                }
                b.add_leaf(A11yNode::new(
                    item_id,
                    Role::ListItem,
                    format!("Peer {i}"),
                    Rect::new(0.0, i as f32 * 24.0, 120.0, 24.0),
                ));
            }
        });
        if let Some(node) = b.node_mut(list_id) {
            node.relations = Relations {
                active_descendant: active_id,
                ..Relations::default()
            };
        }
        Some(list_id)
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
