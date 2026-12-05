//! Modal overlay widget for accessibility isolation and focus trap tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Role, Size, States, Widget,
};

pub struct ModalOverlay {
    id: NodeId,
    dialog_id: NodeId,
    open: Rc<RefCell<bool>>,
    opener: Option<NodeId>,
    pending_focus: Option<Option<NodeId>>,
    background: Box<dyn Widget>,
    dialog_child: Box<dyn Widget>,
    size: Size,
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
            dialog_id,
            open,
            opener: None,
            pending_focus: None,
            background: Box::new(background),
            dialog_child: Box::new(dialog_child),
            size: Size::ZERO,
        }
    }

    pub fn with_opener(mut self, opener: NodeId) -> ModalOverlay {
        self.opener = Some(opener);
        self
    }
}

impl Widget for ModalOverlay {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = max;
        let _ = self.background.layout(cx, max);
        let _ = self.dialog_child.layout(cx, max);
        max
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.background.paint(cx);
        if *self.open.borrow() {
            self.dialog_child.paint(cx);
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !*self.open.borrow()
            && matches!(
                ev,
                Event::Key {
                    key: Key::Char('o'),
                    down: true,
                    ..
                }
            )
        {
            *self.open.borrow_mut() = true;
            cx.request_focus(Some(self.dialog_child.id()));
            cx.request_redraw();
            return Handled::Yes;
        }
        if *self.open.borrow()
            && matches!(
                ev,
                Event::Key {
                    key: Key::Escape,
                    down: true,
                    ..
                }
            )
        {
            *self.open.borrow_mut() = false;
            if let Some(opener) = self.opener {
                cx.request_focus(Some(opener));
            }
            cx.request_redraw();
            return Handled::Yes;
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.background.build_a11y(builder);
        if *self.open.borrow() {
            let mut dialog = A11yNode::new(
                self.dialog_id,
                Role::Dialog,
                "Confirm",
                builder.bounds(self.size),
            );
            dialog.states = States::MODAL;
            dialog.actions.cancel = true;
            builder.with_node(dialog, |b| {
                self.dialog_child.build_a11y(b);
            });
        }
        None
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, v: Option<A11yValue>) -> A11yResult {
        if id == self.dialog_id && action == A11yAction::Cancel && *self.open.borrow() {
            *self.open.borrow_mut() = false;
            if let Some(opener) = self.opener {
                self.pending_focus = Some(Some(opener));
            }
            return A11yResult::Handled;
        }
        let res = self
            .dialog_child
            .perform_a11y(id, action.clone(), v.clone());
        if res != A11yResult::Unsupported {
            return res;
        }
        self.background.perform_a11y(id, action, v)
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.pending_focus.take()
    }

    fn children(&self) -> Vec<&dyn Widget> {
        if *self.open.borrow() {
            vec![self.background.as_ref(), self.dialog_child.as_ref()]
        } else {
            vec![self.background.as_ref()]
        }
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if *self.open.borrow() {
            vec![
                &mut *self.background as &mut dyn Widget,
                &mut *self.dialog_child as &mut dyn Widget,
            ]
        } else {
            vec![&mut *self.background as &mut dyn Widget]
        }
    }
}
