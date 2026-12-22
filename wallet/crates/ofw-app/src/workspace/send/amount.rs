use super::*;
use ofw_ui::{sats_a11y_value, MAX_BTC_SATS};

// Keep compact satoshi text on screen and publish the exact checked integer.
pub(super) struct Amount {
    label: Label,
    name: String,
    value: Option<u64>,
    size: Size,
}
impl Amount {
    pub fn new(name: String, value: Option<u64>, state: &str) -> Self {
        let text = match value {
            None => "Amount unknown".into(),
            Some(n) if n > MAX_BTC_SATS => "Amount invalid".into(),
            Some(n) => format!("{n} sats"),
        };
        let (label, name) = if !state.is_empty() {
            (
                Label::new(format!("{text} · {state}")),
                format!("{name}, {state}"),
            )
        } else if name == "Fee" {
            (
                Label::new(format!("Fee {text}")).style(TextStyle::Strong),
                name,
            )
        } else {
            (Label::new(text), name)
        };
        Self {
            label: label.whole(),
            name,
            value,
            size: Size::ZERO,
        }
    }
}
impl Widget for Amount {
    fn id(&self) -> NodeId {
        self.label.id()
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.label.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        self.label.paint(cx);
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut n = A11yNode::new(self.id(), Role::Text, &self.name, b.bounds(self.size));
        n.value = Some(sats_a11y_value(self.value));
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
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
