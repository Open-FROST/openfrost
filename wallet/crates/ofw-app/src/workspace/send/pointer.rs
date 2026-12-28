use super::*;
use ofw_ui::MouseButton;

// Only live during dispatch of a left button down. The host syncs native
// composition after this event, before the matching button up.
#[derive(Default, Copy, Clone, PartialEq)]
pub(super) enum Pointer {
    #[default]
    Normal,
    Marked,
    Refused,
}

impl Workspace {
    pub(in crate::workspace) fn send_event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            }
        ) && self.flow.first_mark(self.layer.background_mut()).is_some()
        {
            self.flow.pointer.set(Pointer::Marked);
        }
        let handled = cx.dispatch_child(self.bounds(), &mut self.layer, ev);
        let refused = self.flow.pointer.take() == Pointer::Refused;
        if refused {
            let answer = Answer::Finish;
            self.flow.answer = Some(answer);
            self.receive.announcement = Some(Announcement::assertive(answer.warning(None).message));
        }
        if self.settle_send(Check::Event) || refused {
            cx.request_layout(self);
        }
        handled
    }
}

// Keep the button from taking focus or capturing a release during a mark.
// Other clicks still go through the usual hit testing and focus handling.
pub(super) struct SendButton {
    id: NodeId,
    button: Button,
    // None for the one command that may run during a mark.
    pointer: Option<Rc<Cell<Pointer>>>,
    size: Size,
}

impl SendButton {
    pub(super) fn new(button: Button, pointer: Option<Rc<Cell<Pointer>>>) -> Self {
        Self {
            id: NodeId::next(),
            button,
            pointer,
            size: Size::ZERO,
        }
    }
    pub(super) fn with_id(mut self, id: NodeId) -> Self {
        self.button = self.button.with_id(id);
        self
    }
    pub(super) fn primary(mut self) -> Self {
        self.button = self.button.primary();
        self
    }
    pub(super) fn disabled(mut self, disabled: bool) -> Self {
        self.button = self.button.disabled(disabled);
        self
    }

    // The workspace arms the guard for a left press only.
    fn refuses(&self, at: Point) -> bool {
        let Some(pointer) = &self.pointer else {
            return false;
        };
        let hit = Rect::from_origin_size(Point::ZERO, self.size).contains(at);
        let refused = hit && pointer.get() == Pointer::Marked;
        if refused {
            pointer.set(Pointer::Refused);
        }
        refused
    }
}

impl Widget for SendButton {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.button.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::from_origin_size(Point::ZERO, self.size), &self.button);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(ev, Event::MouseDown { at, .. } if self.refuses(*at)) {
            return Handled::Yes;
        }
        let rect = Rect::from_origin_size(Point::ZERO, self.size);
        cx.dispatch_child(rect, &mut self.button, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.button)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.button]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.button]
    }
}
