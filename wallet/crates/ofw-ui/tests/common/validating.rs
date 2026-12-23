//! Text field test widget that rejects a bad value, marks itself invalid and announces why.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, Announcement, AppEffect,
    Event, EventCx, Handled, LayoutCx, NodeId, PaintCx, Role, Size, States, Widget,
};

const SIZE: Size = Size::new(120.0, 28.0);

pub struct ValidatingField {
    id: NodeId,
    value: String,
    invalid: bool,
    queued: Vec<A11yEvent>,
    effects: Vec<AppEffect>,
}

impl ValidatingField {
    pub fn new(id: NodeId) -> ValidatingField {
        ValidatingField {
            id,
            value: String::new(),
            invalid: false,
            queued: Vec::new(),
            effects: Vec::new(),
        }
    }
}

impl Widget for ValidatingField {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        SIZE
    }

    fn paint(&self, _cx: &mut PaintCx) {}

    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::TextField, "Address", b.bounds(SIZE));
        node.states = States::EDITABLE;
        if self.invalid {
            node.states.insert(States::INVALID);
        }
        node.value = Some(A11yValue::Text(self.value.clone().into()));
        node.actions.set_text = true;
        Some(b.add_leaf(node))
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        if id != self.id || action != A11yAction::SetText {
            return A11yResult::Unsupported;
        }
        match v {
            Some(A11yValue::Text(text)) if !text.contains(' ') => {
                self.value = text.into_string();
                self.invalid = false;
                A11yResult::Handled
            }
            _ => {
                self.invalid = true;
                // Like EventCx::announce, the effect is the speech and the event its record.
                let warning = Announcement::assertive("The address isn't valid.");
                self.effects.push(AppEffect::Announce(warning.clone()));
                self.queued.push(A11yEvent::Announcement(warning));
                A11yResult::Rejected
            }
        }
    }

    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.queued)
    }

    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.effects)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
