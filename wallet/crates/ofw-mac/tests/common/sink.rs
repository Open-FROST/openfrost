//! `Sink` is an editable field that takes every event and keeps and publishes none of its text, so
//! a wipe scan sees only the code under test, and no copy outlives the scan into another test's.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, States, Widget,
};

const SINK_SIZE: Size = Size::new(160.0, 32.0);

/// `Sink` holds the field's node id.
pub struct Sink(pub NodeId);

impl Widget for Sink {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        SINK_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.0, Role::TextField, "Sink", b.bounds(SINK_SIZE));
        node.states = States::FOCUSABLE | States::EDITABLE;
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
