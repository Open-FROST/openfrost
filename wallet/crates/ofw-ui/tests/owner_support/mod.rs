//! `Owner` declares a focus stop that its child publishes, and `column` mounts widgets after a
//! quiet plain field.

#![allow(dead_code)]

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, AppEffect, Column, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Role, Size, Widget,
};

use crate::publisher_support::{node, plain, Field, Plain, Shared, PART_SIZE, SECRET};

/// `Owner` declares `stop` as its focus stop, but its child publishes the stop's node through
/// `build_child`. It writes `SECRET` on every event it gets and drains its queue.
pub struct Owner {
    pub id: NodeId,
    pub stop: NodeId,
    pub queued: Shared<Vec<AppEffect>>,
    pub child: Field,
}

impl Widget for Owner {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PART_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, _ev: &Event) -> Handled {
        cx.set_clipboard(self, SECRET.into());
        Handled::Yes
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.with_node(node(self.id, Role::Group, b), |b| {
            let _ = b.build_child(&self.child);
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued.borrow_mut())
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

/// `boxed_owner` builds an `Owner` that shares `queued`.
pub fn boxed_owner(
    id: NodeId,
    stop: NodeId,
    queued: &Shared<Vec<AppEffect>>,
    child: Field,
) -> Box<dyn Widget> {
    let queued = queued.clone();
    Box::new(Owner {
        id,
        stop,
        queued,
        child,
    })
}

/// `column` puts a quiet plain field with the id `quiet` before `widgets`.
pub fn column(quiet: NodeId, widgets: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    let first = Column::new().push(Plain {
        id: quiet,
        ..plain(false)
    });
    Box::new(widgets.into_iter().fold(first, Column::push_boxed))
}
