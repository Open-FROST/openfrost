//! `RoleNode` is a focusable leaf with a fixed role and states, for snapshots of one focused node.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

pub struct RoleNode {
    pub id: NodeId,
    pub role: Role,
    pub states: States,
}

impl Widget for RoleNode {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 28.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, self.role, "F", b.bounds(Size::new(120.0, 28.0)));
        node.states = self.states;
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

/// `snap_for` mounts a new focused `RoleNode` and returns its id and snapshot.
pub fn snap_for(role: Role, states: States) -> (NodeId, A11ySnapshot) {
    let id = NodeId::next();
    (id, snap_of(id, role, states))
}

/// `snap_of` mounts a focused `RoleNode` with `id`, as a remounted widget reusing an id does.
pub fn snap_of(id: NodeId, role: Role, states: States) -> A11ySnapshot {
    let mut app = App::new(
        Box::new(Column::new().push(RoleNode { id, role, states })),
        Theme::light(),
    );
    let _ = app.set_focus(Some(id));
    app.a11y_snapshot()
}
