//! Minimal box and paint-only decoration widget for layout and accessibility tests.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Role, Size, Widget,
};

pub struct TestBox {
    id: NodeId,
    name: Option<String>,
    pref: Option<Size>,
    size: Size,
}

impl TestBox {
    pub fn fill(id: NodeId, name: &str) -> TestBox {
        TestBox {
            id,
            name: Some(name.to_string()),
            pref: None,
            size: Size::ZERO,
        }
    }

    pub fn fixed(id: NodeId, name: &str, size: Size) -> TestBox {
        TestBox {
            id,
            name: Some(name.to_string()),
            pref: Some(size),
            size: Size::ZERO,
        }
    }

    pub fn decoration(id: NodeId, size: Size) -> TestBox {
        TestBox {
            id,
            name: None,
            pref: Some(size),
            size: Size::ZERO,
        }
    }
}

impl Widget for TestBox {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = match self.pref {
            Some(pref) => Size::new(pref.w.min(max.w), pref.h.min(max.h)),
            None => max,
        };
        self.size
    }

    fn paint(&self, _cx: &mut PaintCx) {}

    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let name = self.name.as_ref()?;
        let node = A11yNode::new(self.id, Role::Group, name, builder.bounds(self.size));
        Some(builder.add_leaf(node))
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
