use super::*;

// A keyboard stop with no activation action. A signer response replaces
// its button here so another press cannot advance the payment.
pub(super) struct Marker {
    label: Label,
    role: Role,
    name: String,
    size: Size,
}
impl Marker {
    pub fn heading() -> Self {
        let name = "Review payment";
        Self {
            label: Label::new(name).style(TextStyle::Big),
            role: Role::Heading,
            name: name.into(),
            size: Size::ZERO,
        }
    }
    pub fn response(id: NodeId, slot: u16) -> Self {
        let name = format!("Signed by {slot}");
        Self {
            label: Label::new(&name)
                .style(TextStyle::Strong)
                .whole()
                .with_id(id),
            role: Role::Text,
            name,
            size: Size::ZERO,
        }
    }
}
impl Widget for Marker {
    fn id(&self) -> NodeId {
        self.label.id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.label.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.label.paint(cx)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut n = A11yNode::new(self.id(), self.role, &self.name, b.bounds(self.size));
        n.states.insert(ofw_ui::States::FOCUSABLE);
        n.actions.focus = true;
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.id() && a == A11yAction::Focus {
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}
