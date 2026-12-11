//! Modal overlay widget for accessibility isolation and focus trap tests.
//!
//! The overlay holds a background and a dialog frame. The frame publishes the modal `Dialog` node
//! under its own id, so it sits inside the modal and takes Escape. It stays among the overlay's
//! children while closed, so `App` still drains the focus request it queues on Cancel.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Point, Rect, Role, Size, States, Widget,
};

struct DialogFrame {
    id: NodeId,
    open: Rc<RefCell<bool>>,
    opener: Option<NodeId>,
    pending_focus: Option<Option<NodeId>>,
    child: Box<dyn Widget>,
    size: Size,
    child_size: Size,
}

impl DialogFrame {
    fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    fn close(&mut self) -> Option<NodeId> {
        *self.open.borrow_mut() = false;
        self.opener
    }
}

impl Widget for DialogFrame {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = max;
        self.child_size = self.child.layout(cx, max);
        max
    }

    fn paint(&self, cx: &mut PaintCx) {
        if self.is_open() {
            cx.paint_child(
                Rect::from_origin_size(Point::ZERO, self.child_size),
                self.child.as_ref(),
            );
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let escape = matches!(
            ev,
            Event::Key {
                key: Key::Escape,
                down: true,
                ..
            }
        );
        if !escape || !self.is_open() {
            return Handled::No;
        }
        if let Some(opener) = self.close() {
            cx.request_focus(self, Some(opener));
        }
        cx.request_redraw(self);
        Handled::Yes
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if !self.is_open() {
            return None;
        }
        let mut dialog = A11yNode::new(self.id, Role::Dialog, "Confirm", builder.bounds(self.size));
        dialog.states = States::MODAL;
        dialog.actions.cancel = true;
        Some(builder.with_node(dialog, |b| {
            let _ = b.build_child(self.child.as_ref());
        }))
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        if !self.is_open() {
            return A11yResult::Unsupported;
        }
        if id == self.id && action == A11yAction::Cancel {
            self.pending_focus = self.close().map(Some);
            return A11yResult::Handled;
        }
        self.child.perform_a11y(id, action, v)
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.pending_focus.take()
    }

    fn children(&self) -> Vec<&dyn Widget> {
        if self.is_open() {
            vec![self.child.as_ref()]
        } else {
            Vec::new()
        }
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.is_open() {
            vec![self.child.as_mut()]
        } else {
            Vec::new()
        }
    }
}

pub struct ModalOverlay {
    id: NodeId,
    background: Box<dyn Widget>,
    background_size: Size,
    frame: DialogFrame,
}

impl ModalOverlay {
    pub fn new(
        id: NodeId,
        dialog_id: NodeId,
        open: Rc<RefCell<bool>>,
        background: impl Widget + 'static,
        dialog_child: impl Widget + 'static,
    ) -> ModalOverlay {
        ModalOverlay {
            id,
            background: Box::new(background),
            background_size: Size::ZERO,
            frame: DialogFrame {
                id: dialog_id,
                open,
                opener: None,
                pending_focus: None,
                child: Box::new(dialog_child),
                size: Size::ZERO,
                child_size: Size::ZERO,
            },
        }
    }

    pub fn with_opener(mut self, opener: NodeId) -> ModalOverlay {
        self.frame.opener = Some(opener);
        self
    }
}

impl Widget for ModalOverlay {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.background_size = self.background.layout(cx, max);
        let _ = self.frame.layout(cx, max);
        max
    }

    fn paint(&self, cx: &mut PaintCx) {
        let background = Rect::from_origin_size(Point::ZERO, self.background_size);
        cx.paint_child(background, self.background.as_ref());
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.frame.size),
            &self.frame,
        );
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let open_key = matches!(
            ev,
            Event::Key {
                key: Key::Char('o'),
                down: true,
                ..
            }
        );
        if !open_key || self.frame.is_open() {
            return Handled::No;
        }
        *self.frame.open.borrow_mut() = true;
        cx.request_focus(self, Some(self.frame.child.id()));
        cx.request_redraw(self);
        Handled::Yes
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let _ = builder.build_child(self.background.as_ref());
        let _ = builder.build_child(&self.frame);
        None
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        let res = self.frame.perform_a11y(id, action.clone(), v.clone());
        if res != A11yResult::Unsupported {
            return res;
        }
        self.background.perform_a11y(id, action, v)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.background.as_ref(), &self.frame]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.background.as_mut(), &mut self.frame]
    }
}
